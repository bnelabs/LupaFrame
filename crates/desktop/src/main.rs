#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(any(target_os = "linux", windows))]
mod app;
#[cfg(any(target_os = "linux", windows))]
mod smoke;

#[cfg(any(target_os = "linux", windows))]
fn main() -> std::process::ExitCode {
    app::main()
}

#[cfg(not(any(target_os = "linux", windows)))]
fn main() {
    eprintln!("Use the native LupaFrame app on macOS.");
    std::process::exit(1);
}
