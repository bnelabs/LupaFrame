use std::path::PathBuf;

use lupa_host::{Viewer, bundled_web_root, launch_browser};

fn web_root() -> std::io::Result<PathBuf> {
    if let Some(bundled) = bundled_web_root()? {
        return Ok(bundled);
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
    let viewer = Viewer::bind(web_root()?, port.unwrap_or(4380)).await?;
    let url = viewer.url();
    println!("LupaFrame is running at {url}");
    if open && let Err(error) = launch_browser(&url) {
        eprintln!("Could not open the browser ({error}). Open {url} manually.");
    }
    viewer.serve().await?;
    Ok(())
}
