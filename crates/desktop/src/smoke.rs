use std::{
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
};

use serde_json::{Value, json};
use tao::event_loop::EventLoopProxy;
use wry::WebViewBuilder;

pub enum Event {
    Viewer(String),
    Exported(bool),
}

const WITHOUT_WEBGL: &str = r#"
    (() => {
        const getContext = HTMLCanvasElement.prototype.getContext;
        HTMLCanvasElement.prototype.getContext = function(kind, ...options) {
            return kind === "webgl2" ? null : getContext.call(this, kind, ...options);
        };
    })();
"#;

pub struct Smoke<'a> {
    report: &'a Path,
    url: &'a str,
    export: PathBuf,
    page: Option<Value>,
    exported: Option<bool>,
}

impl<'a> Smoke<'a> {
    pub fn new(report: &'a Path, url: &'a str) -> Self {
        Self {
            report,
            url,
            export: report.with_file_name("lupaframe-axial-027.stl"),
            page: None,
            exported: None,
        }
    }

    pub fn configure<'b>(
        &self,
        builder: WebViewBuilder<'b>,
        events: EventLoopProxy<Event>,
        blob_origin: String,
    ) -> WebViewBuilder<'b> {
        let origin = format!("{}/", self.url);
        let export = self.export.clone();
        let export_events = events.clone();
        let builder = if std::env::var("LUPA_SMOKE_MRI_ONLY").is_ok_and(|value| value == "1") {
            builder.with_initialization_script(WITHOUT_WEBGL)
        } else {
            builder
        };
        builder
            .with_initialization_script(include_str!("smoke.js"))
            .with_ipc_handler(move |request| {
                if request.uri().to_string().starts_with(&origin) {
                    let _ = events.send_event(Event::Viewer(request.into_body()));
                }
            })
            .with_download_started_handler(move |url, path| {
                if !url.starts_with(&blob_origin) {
                    return false;
                }
                path.clone_from(&export);
                true
            })
            .with_download_completed_handler(move |_, _, success| {
                let _ = export_events.send_event(Event::Exported(success));
            })
    }

    pub fn record(&mut self, event: Event) -> bool {
        match event {
            Event::Viewer(message) => {
                self.page = Some(serde_json::from_str(&message).unwrap_or_else(
                    |_| json!({ "error": "The viewer sent an invalid smoke test report." }),
                ));
            }
            Event::Exported(success) => self.exported = Some(success),
        }
        self.page
            .as_ref()
            .is_some_and(|page| page.get("error").is_some() || self.exported.is_some())
    }

    pub fn finish(self) -> Result<(), Box<dyn std::error::Error>> {
        let page = self
            .page
            .ok_or("The window closed before the viewer responded.")?;
        if let Some(error) = page["error"].as_str() {
            return Err(error.to_owned().into());
        }
        if self.exported != Some(true) {
            return Err("The webview did not finish saving the STL.".into());
        }
        let mut file = fs::File::open(self.export)?;
        let bytes = file.metadata()?.len();
        let mut header = [0; 84];
        file.read_exact(&mut header)?;
        let triangles = u32::from_le_bytes(header[80..84].try_into()?);
        if triangles == 0 || bytes != 84 + 50 * u64::from(triangles) {
            return Err(io::Error::other("The exported STL has an invalid size.").into());
        }
        fs::write(
            self.report,
            json!({ "viewer": page, "url": self.url, "bytes": bytes, "triangles": triangles })
                .to_string(),
        )?;
        Ok(())
    }
}
