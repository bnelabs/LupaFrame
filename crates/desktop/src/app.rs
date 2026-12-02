use std::{
    error::Error,
    fs,
    path::{Path, PathBuf},
    process::ExitCode,
};

use lupa_desktop::review_server;
use lupa_host::launch_browser;
use reqwest::Url;
use tao::{
    dpi::LogicalSize,
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder},
    platform::run_return::EventLoopExtRunReturn,
    window::{Window, WindowBuilder},
};
use wry::{NewWindowResponse, WebContext, WebView, WebViewBuilder};

use crate::smoke::{self, Smoke};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

const TITLE: &str = "LupaFrame (WIP) · Find it together.";

pub fn main() -> ExitCode {
    let mut args = std::env::args_os().skip(1);
    let mut smoke = None;
    match args
        .next()
        .as_deref()
        .map(|arg| arg.to_str().unwrap_or_default())
    {
        None => {}
        Some("--version") => {
            println!("LupaFrame {} (work in progress)", env!("CARGO_PKG_VERSION"));
            return ExitCode::SUCCESS;
        }
        Some("--help" | "-h") => {
            println!("Open LupaFrame to view the bundled MRI practice cases.");
            return ExitCode::SUCCESS;
        }
        Some("--smoke-report") => match args.next().map(PathBuf::from) {
            Some(path) if path.is_absolute() && args.next().is_none() => {
                smoke = Some(path);
            }
            _ => {
                eprintln!("--smoke-report requires an absolute output path.");
                return ExitCode::FAILURE;
            }
        },
        Some(_) => {
            eprintln!("Use lupaframe --help for available arguments.");
            return ExitCode::FAILURE;
        }
    }
    match run(smoke.as_deref()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            let message = error.to_string();
            eprintln!("{message}");
            if let Some(path) = smoke {
                let _ = fs::write(path, serde_json::json!({ "error": message }).to_string());
            } else {
                show_error(&message);
            }
            ExitCode::FAILURE
        }
    }
}

fn run(smoke_report: Option<&Path>) -> Result<()> {
    let workbench = std::env::current_exe()?
        .parent()
        .map(|parent| parent.join("workbench"))
        .filter(|root| {
            root.join("index.html").is_file()
                && root.join("pkg/lupa_workbench.js").is_file()
                && root.join("pkg/lupa_workbench_bg.wasm").is_file()
        })
        .ok_or("LupaFrame could not find its workbench. Extract the whole download and keep the workbench folder beside LupaFrame.")?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;
    let review_directory = match smoke_report {
        Some(report) => report.with_file_name("practice-reviews"),
        None => dirs::data_local_dir()
            .ok_or("LupaFrame could not find your local app data directory.")?
            .join("LupaFrame")
            .join("Practice Reviews"),
    };
    let (viewer, review_token) =
        runtime.block_on(review_server::bind(workbench, review_directory))?;
    let url = viewer.url();
    let server = runtime.spawn(viewer.serve());

    let local = Url::parse(&url)?.origin();
    let mut smoke = smoke_report.map(|path| Smoke::new(path, &url));
    #[cfg(target_os = "linux")]
    gtk::init().map_err(|_| "LupaFrame requires a Linux desktop session.")?;
    let mut events = EventLoopBuilder::<smoke::Event>::with_user_event().build();
    let window = build_window(&events)?;
    let profile = tempfile::Builder::new()
        .prefix("lupaframe-view-")
        .tempdir()?;
    let mut context = WebContext::new(Some(profile.path().to_path_buf()));
    let view = WebViewBuilder::new_with_web_context(&mut context)
        .with_url(&url)
        .with_initialization_script(format!(
            "if (window.top === window && location.origin === {url:?}) {{ window.lupaReviewToken = {review_token:?}; }}"
        ))
        .with_devtools(false)
        .with_navigation_handler(move |target| {
            Url::parse(&target).is_ok_and(|target| target.origin() == local)
        })
        .with_new_window_req_handler(|target, _| {
            if Url::parse(&target).is_ok_and(|target| matches!(target.scheme(), "http" | "https"))
                && let Err(error) = launch_browser(&target)
            {
                show_error(&format!(
                    "LupaFrame could not open the source link. {error}"
                ));
            }
            NewWindowResponse::Deny
        });
    let blob_origin = format!("blob:{url}/");
    let view = if let Some(smoke) = &smoke {
        smoke.configure(view, events.create_proxy(), blob_origin)
    } else {
        #[cfg(target_os = "linux")]
        let view = view.with_download_started_handler(move |target, path| {
            target.starts_with(&blob_origin) && prepare_download(path)
        });
        view
    };
    let view = build_view(view, &window)?;
    window.set_visible(true);

    let loop_status = events.run_return(|event, _, control| match event {
        Event::NewEvents(_) => *control = ControlFlow::Wait,
        Event::WindowEvent {
            event: WindowEvent::CloseRequested | WindowEvent::Destroyed,
            window_id,
            ..
        } if window_id == window.id() => *control = ControlFlow::Exit,
        Event::UserEvent(event) => {
            if let Some(smoke) = &mut smoke
                && smoke.record(event)
            {
                request_close(&window);
            }
        }
        _ => {}
    });
    drop(view);
    drop(window);
    drop(context);
    server.abort();
    runtime.block_on(async {
        let _ = server.await;
    });
    if let Some(smoke) = smoke {
        smoke.finish()?;
    }
    if loop_status != 0 {
        return Err(format!("The desktop event loop stopped with status {loop_status}.").into());
    }
    Ok(())
}

fn build_window(events: &tao::event_loop::EventLoop<smoke::Event>) -> Result<Window> {
    let builder = WindowBuilder::new()
        .with_title(TITLE)
        .with_inner_size(LogicalSize::new(1180, 760))
        .with_min_inner_size(LogicalSize::new(520, 460))
        .with_visible(false);
    #[cfg(windows)]
    let builder = {
        use tao::platform::windows::{IconExtWindows, WindowBuilderExtWindows};
        use tao::window::Icon;
        let icon = Icon::from_resource(1, None)?;
        builder
            .with_taskbar_icon(Some(icon.clone()))
            .with_window_icon(Some(icon))
    };
    let window = builder.build(events)?;
    #[cfg(target_os = "linux")]
    {
        use gtk::gdk_pixbuf::{PixbufLoader, prelude::PixbufLoaderExt};
        use gtk::prelude::GtkWindowExt;
        use tao::platform::unix::WindowExtUnix;
        let icon = PixbufLoader::with_type("svg")?;
        icon.set_size(64, 64);
        icon.write(include_bytes!("../../../native/assets/lupaframe-icon.svg"))?;
        icon.close()?;
        window.gtk_window().set_icon(icon.pixbuf().as_ref());
    }
    Ok(window)
}

#[cfg(windows)]
fn build_view<'a>(builder: WebViewBuilder<'a>, window: &'a Window) -> Result<WebView> {
    Ok(builder
        .build(window)
        .map_err(|error| format!("LupaFrame could not start Microsoft Edge WebView2. Install or repair the WebView2 Runtime and try again. {error}"))?)
}

#[cfg(target_os = "linux")]
fn build_view<'a>(builder: WebViewBuilder<'a>, window: &'a Window) -> Result<WebView> {
    use tao::platform::unix::WindowExtUnix;
    use wry::WebViewBuilderExtUnix;

    let content = window
        .default_vbox()
        .ok_or("The main window has no content container.")?;
    Ok(builder.build_gtk(content)?)
}

#[cfg(target_os = "linux")]
fn prepare_download(path: &std::path::Path) -> bool {
    use gtk::glib::{UserDirectory, user_special_dir};

    let Some(downloads) =
        user_special_dir(UserDirectory::Downloads).filter(|downloads| path.starts_with(downloads))
    else {
        show_error("Set your desktop Downloads folder before exporting an STL.");
        return false;
    };
    if let Err(error) = fs::create_dir_all(downloads) {
        show_error(&format!(
            "LupaFrame could not open your Downloads folder. {error}"
        ));
        return false;
    }
    true
}

#[cfg(windows)]
fn request_close(window: &Window) {
    use tao::platform::windows::WindowExtWindows;
    use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_CLOSE};
    // Send the same message as the native title-bar close button.
    unsafe { PostMessageW(window.hwnd() as _, WM_CLOSE, 0, 0) };
}

#[cfg(target_os = "linux")]
fn request_close(window: &Window) {
    use gtk::prelude::GtkWindowExt;
    use tao::platform::unix::WindowExtUnix;
    window.gtk_window().close();
}

#[cfg(windows)]
fn show_error(message: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MessageBoxW};
    let title: Vec<_> = "LupaFrame\0".encode_utf16().collect();
    let message: Vec<_> = message.encode_utf16().chain([0]).collect();
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            message.as_ptr(),
            title.as_ptr(),
            MB_ICONERROR,
        )
    };
}

#[cfg(target_os = "linux")]
fn show_error(message: &str) {
    use gtk::prelude::{DialogExt, WidgetExt};
    if gtk::init().is_ok() {
        let dialog = gtk::MessageDialog::new(
            None::<&gtk::Window>,
            gtk::DialogFlags::MODAL,
            gtk::MessageType::Error,
            gtk::ButtonsType::Close,
            message,
        );
        dialog.run();
        dialog.hide();
    }
}
