use std::{cell::RefCell, rc::Rc};

use serde::Deserialize;
use serde_json::json;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::{
    Document, Event, HtmlElement, HtmlInputElement, HtmlSelectElement, Request, RequestInit,
    Response, Url,
};

use crate::{enabled, get, hidden, on, text, window};

#[derive(Default)]
struct PrinterState {
    checked: bool,
    busy: bool,
    generation: u32,
    ticket: Option<String>,
}

#[derive(Clone, Copy)]
enum Action {
    Check,
    Upload,
    Start,
}

#[derive(Deserialize)]
struct PrinterResponse {
    state: Option<String>,
    ready: Option<bool>,
    ticket: Option<String>,
    file: Option<String>,
    message: Option<String>,
}

fn input(document: &Document, id: &str) -> HtmlInputElement {
    get(document, id)
}

fn status(document: &Document, message: &str, error: bool) {
    let element = get::<HtmlElement>(document, "printer-status");
    element.set_text_content(Some(message));
    element.set_hidden(message.is_empty());
    element
        .set_attribute("data-kind", if error { "error" } else { "status" })
        .ok();
}

fn refresh(document: &Document, state: &PrinterState) {
    let fields = get::<HtmlElement>(document, "printer-fields");
    if state.busy {
        fields.set_attribute("disabled", "").ok();
    } else {
        fields.remove_attribute("disabled").ok();
    }
    let selected = input(document, "gcode")
        .files()
        .is_some_and(|files| files.length() > 0);
    enabled(document, "upload-gcode", state.checked && selected);
    hidden(document, "open-confirm", state.ticket.is_none());
    if state.ticket.is_none() {
        hidden(document, "print-confirm", true);
    }
}

fn browser_error(_: JsValue) -> String {
    "The local printer connection could not be reached.".into()
}

fn request(document: &Document, action: Action, state: &PrinterState) -> Result<Request, String> {
    let software = get::<HtmlSelectElement>(document, "printer-software").value();
    let address = input(document, "printer-address").value();
    let address = Url::new(address.trim())
        .map_err(|_| "Enter the address shown by your printer software.")?;
    let key = input(document, "printer-key").value();
    if software == "octoprint" && key.trim().is_empty() {
        return Err("Enter the OctoPrint API key.".into());
    }
    let options = RequestInit::new();
    options.set_method("POST");
    let mut name = None;
    let route = match action {
        Action::Check => "check",
        Action::Upload => {
            let file = input(document, "gcode")
                .files()
                .and_then(|files| files.get(0))
                .ok_or("Choose a .gcode file.")?;
            if !file.name().to_ascii_lowercase().ends_with(".gcode") {
                return Err("Choose a .gcode file sliced for this printer.".into());
            }
            if file.size() > (32 * 1024 * 1024) as f64 {
                return Err("The G-code file is larger than 32 MB.".into());
            }
            name = Some(
                file.name()
                    .chars()
                    .map(|c| if c.is_ascii() { c } else { '_' })
                    .collect::<String>(),
            );
            options.set_body(&file.into());
            "upload"
        }
        Action::Start => {
            let ticket = state
                .ticket
                .as_deref()
                .ok_or("Upload the file before starting a print.")?;
            options.set_body(&JsValue::from_str(&json!({ "ticket": ticket }).to_string()));
            "start"
        }
    };
    let request = Request::new_with_str_and_init(&format!("/api/printer/{route}"), &options)
        .map_err(browser_error)?;
    let headers = request.headers();
    for (name, value) in [
        ("x-lupaframe", "1"),
        ("x-printer-software", software.as_str()),
        ("x-printer-address", address.href().as_str()),
        ("x-printer-key", key.trim()),
    ] {
        headers.set(name, value).map_err(browser_error)?;
    }
    if let Some(name) = name {
        headers
            .set("x-print-filename", &name)
            .map_err(browser_error)?;
    }
    if matches!(action, Action::Start) {
        headers
            .set("content-type", "application/json")
            .map_err(browser_error)?;
    }
    Ok(request)
}

async fn send(request: &Request) -> Result<PrinterResponse, String> {
    let response = JsFuture::from(window().fetch_with_request(request))
        .await
        .map_err(browser_error)?
        .dyn_into::<Response>()
        .map_err(browser_error)?;
    let body = JsFuture::from(response.text().map_err(browser_error)?)
        .await
        .map_err(browser_error)?;
    let parsed: PrinterResponse = serde_json::from_str(&body.as_string().unwrap_or_default())
        .map_err(|_| "The local printer connection returned an unreadable response.".to_owned())?;
    if response.ok() {
        Ok(parsed)
    } else {
        Err(parsed
            .message
            .unwrap_or_else(|| "The printer rejected the request.".into()))
    }
}

fn perform(document: Document, state: Rc<RefCell<PrinterState>>, action: Action) {
    if state.borrow().busy {
        return;
    }
    let request = match request(&document, action, &state.borrow()) {
        Ok(request) => request,
        Err(error) => {
            status(&document, &error, true);
            return;
        }
    };
    let generation = state.borrow().generation;
    state.borrow_mut().busy = true;
    if matches!(action, Action::Check) {
        state.borrow_mut().checked = false;
        state.borrow_mut().ticket = None;
    }
    status(
        &document,
        match action {
            Action::Check => "Checking connection…",
            Action::Upload => "Uploading the G-code…",
            Action::Start => "Sending the start request…",
        },
        false,
    );
    refresh(&document, &state.borrow());
    spawn_local(async move {
        let result = send(&request).await;
        let mut state = state.borrow_mut();
        state.busy = false;
        if state.generation != generation {
            refresh(&document, &state);
            return;
        }
        let message = match result {
            Ok(response) => match action {
                Action::Check => {
                    state.checked = true;
                    if response.ready == Some(true) {
                        "Printer is ready.".to_owned()
                    } else {
                        format!(
                            "Printer reached. Status · {}",
                            response.state.unwrap_or_else(|| "unknown".into())
                        )
                    }
                }
                Action::Upload => {
                    state.ticket = response.ticket;
                    "G-code uploaded. You can start it when the printer is ready.".to_owned()
                }
                Action::Start => {
                    state.ticket = None;
                    format!(
                        "Printer accepted {}",
                        response.file.unwrap_or_else(|| "the print".into())
                    )
                }
            },
            Err(message) => {
                status(&document, &message, true);
                if matches!(action, Action::Start) {
                    hidden(&document, "print-confirm", true);
                }
                refresh(&document, &state);
                return;
            }
        };
        status(&document, &message, false);
        refresh(&document, &state);
    });
}

pub fn listen(document: Document) {
    let state = Rc::new(RefCell::new(PrinterState::default()));
    for (id, action) in [
        ("check-printer", Action::Check),
        ("upload-gcode", Action::Upload),
        ("start-print", Action::Start),
    ] {
        let element = get::<HtmlElement>(&document, id);
        let document = document.clone();
        let state = state.clone();
        on(&element, "click", move |_: Event| {
            perform(document.clone(), state.clone(), action)
        });
    }
    for (id, event_name) in [
        ("printer-software", "change"),
        ("printer-address", "input"),
        ("printer-key", "input"),
        ("gcode", "change"),
        ("print-dialog", "close"),
    ] {
        let element = get::<HtmlElement>(&document, id);
        let document = document.clone();
        let state = state.clone();
        on(&element, event_name, move |_: Event| {
            let mut state = state.borrow_mut();
            state.generation = state.generation.wrapping_add(1);
            state.ticket = None;
            if id == "print-dialog" {
                input(&document, "gcode").set_value("");
            } else if id != "gcode" {
                state.checked = false;
            }
            if id == "printer-software" {
                let moonraker = get::<HtmlSelectElement>(&document, id).value() == "moonraker";
                input(&document, "printer-address").set_placeholder(if moonraker {
                    "http://printer.local:7125"
                } else {
                    "http://octopi.local"
                });
                text(
                    &document,
                    "printer-key-label",
                    if moonraker {
                        "API key (if required)"
                    } else {
                        "API key"
                    },
                );
            }
            status(&document, "", false);
            refresh(&document, &state);
        });
    }
    for (id, is_hidden) in [("open-confirm", false), ("cancel-start", true)] {
        let element = get::<HtmlElement>(&document, id);
        let document = document.clone();
        on(&element, "click", move |_: Event| {
            hidden(&document, "print-confirm", is_hidden);
            get::<HtmlElement>(
                &document,
                if is_hidden {
                    "open-confirm"
                } else {
                    "cancel-start"
                },
            )
            .focus()
            .ok();
        });
    }
}
