use std::{
    collections::HashMap,
    net::{IpAddr, Ipv4Addr, SocketAddr},
    path::PathBuf,
    process::Command,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use axum::{
    Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::post,
};
use reqwest::{Client, Method, RequestBuilder, Url, multipart, redirect};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tower_http::services::ServeDir;
use uuid::Uuid;

const LIMIT: usize = 32 * 1024 * 1024;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Software {
    OctoPrint,
    Moonraker,
}

#[derive(Clone)]
struct Bridge {
    port: u16,
    tickets: Arc<Mutex<HashMap<Uuid, Upload>>>,
}

struct Upload {
    expires: Instant,
    software: Software,
    base: Url,
    name: String,
}

struct Printer {
    software: Software,
    base: Url,
    key: String,
    client: Client,
}

struct ApiError(StatusCode, &'static str);

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, Json(json!({ "message": self.1 }))).into_response()
    }
}

type ApiResult<T> = Result<T, ApiError>;

fn bad(message: &'static str) -> ApiError {
    ApiError(StatusCode::BAD_REQUEST, message)
}

fn upstream(message: &'static str) -> ApiError {
    ApiError(StatusCode::BAD_GATEWAY, message)
}

fn header<'a>(headers: &'a HeaderMap, name: &str) -> &'a str {
    headers
        .get(name)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("")
}

fn permitted(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => ip.is_loopback() || ip.is_private(),
        IpAddr::V6(ip) => ip.is_loopback() || ip.is_unique_local(),
    }
}

impl Printer {
    async fn from_request(bridge: &Bridge, headers: &HeaderMap) -> ApiResult<Self> {
        let host = header(headers, "host");
        let local = format!("127.0.0.1:{}", bridge.port);
        let localhost = format!("localhost:{}", bridge.port);
        let origin = header(headers, "origin");
        if header(headers, "x-lupaframe") != "1"
            || (host != local && host != localhost)
            || (!origin.is_empty() && origin != format!("http://{host}"))
        {
            return Err(ApiError(
                StatusCode::FORBIDDEN,
                "Open LupaFrame on this computer to use the printer connection.",
            ));
        }
        let software = match header(headers, "x-printer-software") {
            "octoprint" => Software::OctoPrint,
            "moonraker" => Software::Moonraker,
            _ => return Err(bad("Choose OctoPrint or Moonraker.")),
        };
        let mut base = Url::parse(header(headers, "x-printer-address"))
            .map_err(|_| bad("Enter the printer address, including http:// or https://."))?;
        if !matches!(base.scheme(), "http" | "https")
            || base.host_str().is_none()
            || !base.username().is_empty()
            || base.password().is_some()
            || base.query().is_some()
            || base.fragment().is_some()
        {
            return Err(bad(
                "Enter the local printer address without credentials or query parameters.",
            ));
        }
        base.set_path(&format!("{}/", base.path().trim_end_matches('/')));
        let hostname = base.host_str().unwrap().trim_matches(['[', ']']);
        let port = base.port_or_known_default().unwrap();
        let addresses = tokio::time::timeout(
            Duration::from_secs(4),
            tokio::net::lookup_host((hostname, port)),
        )
        .await
        .map_err(|_| upstream("The printer address did not resolve in time."))?
        .map_err(|_| upstream("The printer address could not be resolved."))?;
        let destination = addresses
            .into_iter()
            .find(|addr| permitted(addr.ip()))
            .ok_or_else(|| bad("Use a printer address on your local network."))?;
        let key = header(headers, "x-printer-key").to_owned();
        if software == Software::OctoPrint && key.is_empty() {
            return Err(bad("Enter the OctoPrint API key."));
        }
        let client = Client::builder()
            .no_proxy()
            .redirect(redirect::Policy::none())
            .connect_timeout(Duration::from_secs(4))
            .timeout(Duration::from_secs(9))
            .resolve(hostname, destination)
            .build()
            .map_err(|_| upstream("The printer connection could not be set up."))?;
        Ok(Self {
            software,
            base,
            key,
            client,
        })
    }

    fn request(&self, method: Method, route: &str) -> RequestBuilder {
        let request = self
            .client
            .request(method, self.base.join(route).expect("fixed printer route"));
        if self.key.is_empty() {
            request
        } else {
            request.header("X-Api-Key", &self.key)
        }
    }

    async fn send(request: RequestBuilder) -> ApiResult<reqwest::Response> {
        let response = request.send().await.map_err(|error| {
            if error.is_timeout() {
                upstream(
                    "The printer did not respond in time. Check its status before trying again.",
                )
            } else {
                upstream(
                    "The printer could not be reached. Check its address and network connection.",
                )
            }
        })?;
        match response.status() {
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => Err(ApiError(
                StatusCode::UNAUTHORIZED,
                "The printer rejected the API key or its permissions.",
            )),
            StatusCode::CONFLICT => Err(ApiError(
                StatusCode::CONFLICT,
                "The printer is busy or cannot accept that job.",
            )),
            status if !status.is_success() => Err(upstream(
                "The printer rejected the request. Check the address and printer status.",
            )),
            _ => Ok(response),
        }
    }

    async fn json(request: RequestBuilder) -> ApiResult<Value> {
        let mut response = Self::send(request).await?;
        let mut bytes = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| upstream("The printer response ended early."))?
        {
            if bytes.len() + chunk.len() > 262_144 {
                return Err(upstream("The printer returned an oversized response."));
            }
            bytes.extend_from_slice(&chunk);
        }
        serde_json::from_slice(&bytes)
            .map_err(|_| upstream("The address did not return a printer API response."))
    }

    async fn status(&self) -> ApiResult<(String, bool)> {
        match self.software {
            Software::OctoPrint => {
                let value = Self::json(self.request(Method::GET, "api/connection")).await?;
                let state = value
                    .pointer("/current/state")
                    .and_then(Value::as_str)
                    .ok_or_else(|| {
                        upstream("The address did not return an OctoPrint connection status.")
                    })?;
                Ok((state.to_owned(), state == "Operational"))
            }
            Software::Moonraker => {
                let value = Self::json(self.request(Method::GET, "server/info")).await?;
                let state = value
                    .pointer("/result/klippy_state")
                    .and_then(Value::as_str)
                    .ok_or_else(|| {
                        upstream("The address did not return a Moonraker connection status.")
                    })?;
                if state != "ready" {
                    return Ok((state.to_owned(), false));
                }
                let value = Self::json(
                    self.request(Method::GET, "printer/objects/query")
                        .query(&[("print_stats", "")]),
                )
                .await?;
                let state = value
                    .pointer("/result/status/print_stats/state")
                    .and_then(Value::as_str)
                    .ok_or_else(|| {
                        upstream("Moonraker did not report the printer's job status.")
                    })?;
                Ok((
                    state.to_owned(),
                    matches!(state, "standby" | "complete" | "cancelled"),
                ))
            }
        }
    }
}

async fn check(State(bridge): State<Bridge>, headers: HeaderMap) -> ApiResult<Json<Value>> {
    let printer = Printer::from_request(&bridge, &headers).await?;
    let (state, ready) = printer.status().await?;
    Ok(Json(json!({ "state": state, "ready": ready })))
}

async fn upload(
    State(bridge): State<Bridge>,
    headers: HeaderMap,
    body: Bytes,
) -> ApiResult<Json<Value>> {
    let original = header(&headers, "x-print-filename");
    if body.is_empty() || original.len() > 180 || !original.to_ascii_lowercase().ends_with(".gcode")
    {
        return Err(bad("Choose a sliced .gcode file."));
    }
    let printer = Printer::from_request(&bridge, &headers).await?;
    let ticket = Uuid::new_v4();
    let stem: String = original[..original.len() - 6]
        .chars()
        .take(48)
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let name = format!("LF-{}-{stem}.gcode", &ticket.simple().to_string()[..12]);
    let file = multipart::Part::bytes(body.to_vec()).file_name(name.clone());
    let form = multipart::Form::new()
        .part("file", file)
        .text("print", "false");
    let (route, form) = match printer.software {
        Software::OctoPrint => ("api/files/local", form.text("select", "false")),
        Software::Moonraker => ("server/files/upload", form.text("root", "gcodes")),
    };
    Printer::send(
        printer
            .request(Method::POST, route)
            .timeout(Duration::from_secs(45))
            .multipart(form),
    )
    .await?;
    let now = Instant::now();
    let mut tickets = bridge.tickets.lock().unwrap();
    tickets.retain(|_, upload| upload.expires > now);
    tickets.insert(
        ticket,
        Upload {
            expires: now + Duration::from_secs(3600),
            software: printer.software,
            base: printer.base,
            name: name.clone(),
        },
    );
    Ok(Json(json!({ "file": name, "ticket": ticket.to_string() })))
}

#[derive(Deserialize)]
struct PrintRequest {
    ticket: String,
}

async fn start(
    State(bridge): State<Bridge>,
    headers: HeaderMap,
    Json(body): Json<PrintRequest>,
) -> ApiResult<Json<Value>> {
    let printer = Printer::from_request(&bridge, &headers).await?;
    let ticket = Uuid::parse_str(&body.ticket)
        .map_err(|_| bad("Upload the file before starting a print."))?;
    let matches_printer = |upload: &Upload| {
        upload.expires > Instant::now()
            && upload.base == printer.base
            && upload.software == printer.software
    };
    if !bridge
        .tickets
        .lock()
        .unwrap()
        .get(&ticket)
        .is_some_and(matches_printer)
    {
        return Err(bad(
            "Upload the file to this printer before starting a print.",
        ));
    }
    if !printer.status().await?.1 {
        return Err(ApiError(
            StatusCode::CONFLICT,
            "The printer is not ready. Check its status and try again.",
        ));
    }
    // Consume the receipt before starting. A timeout can mean a printer already began the job.
    let upload = bridge
        .tickets
        .lock()
        .unwrap()
        .remove(&ticket)
        .ok_or_else(|| bad("This print request was already submitted."))?;
    let request = match printer.software {
        Software::OctoPrint => printer
            .request(Method::POST, &format!("api/files/local/{}", upload.name))
            .json(&json!({ "command": "select", "print": true })),
        Software::Moonraker => printer
            .request(Method::POST, "printer/print/start")
            .json(&json!({ "filename": upload.name })),
    };
    Printer::send(request).await?;
    Ok(Json(json!({ "file": upload.name })))
}

fn web_root() -> std::io::Result<PathBuf> {
    let executable = std::env::current_exe()?;
    if let Some(directory) = executable.parent() {
        let bundled = directory.join("web");
        if bundled.join("index.html").is_file() {
            return Ok(bundled);
        }
    }
    let development = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../web");
    if development.join("index.html").is_file() {
        return Ok(development);
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::NotFound,
        "The web assets are missing. Keep the web folder next to this executable.",
    ))
}

fn launch_browser(url: &str) -> std::io::Result<()> {
    let mut command = if cfg!(windows) {
        let mut command = Command::new("rundll32.exe");
        command.arg("url.dll,FileProtocolHandler");
        command
    } else if cfg!(target_os = "macos") {
        Command::new("open")
    } else {
        Command::new("xdg-open")
    };
    let mut child = command.arg(url).spawn()?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut port = None;
    let mut open = false;
    for argument in std::env::args().skip(1) {
        match argument.as_str() {
            "--open" => open = true,
            "--no-open" => open = false,
            "--version" => {
                println!("LupaFrame {} (work in progress)", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            "--help" | "-h" => {
                println!("Usage: lupa-host [--open | --no-open] [PORT]");
                return Ok(());
            }
            _ if port.is_none() => port = Some(argument.parse::<u16>()?),
            _ => return Err("Use lupa-host --help for available arguments.".into()),
        }
    }
    let port = port.unwrap_or(4380);
    let web = web_root()?;
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).await?;
    let address: SocketAddr = listener.local_addr()?;
    let app = Router::new()
        .route("/api/printer/check", post(check))
        .route(
            "/api/printer/upload",
            post(upload).layer(DefaultBodyLimit::max(LIMIT)),
        )
        .route("/api/printer/start", post(start))
        .fallback_service(ServeDir::new(web))
        .with_state(Bridge {
            port: address.port(),
            tickets: Arc::default(),
        });
    let url = format!("http://{address}");
    println!("LupaFrame is running at {url}");
    if open && let Err(error) = launch_browser(&url) {
        eprintln!("Could not open the browser ({error}). Open {url} manually.");
    }
    axum::serve(listener, app).await?;
    Ok(())
}
