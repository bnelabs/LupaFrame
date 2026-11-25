use std::{cell::RefCell, rc::Rc};

use glam::Vec3;
use lupa_case::mechanics::Specimen;
use lupa_render::{Orbit, Renderer};
use wasm_bindgen::{JsCast, closure::Closure};
use web_sys::{
    Document, Event, HtmlButtonElement, HtmlCanvasElement, HtmlDialogElement, HtmlInputElement,
    ResizeObserver,
};

use crate::{canvas_size, create_renderer, get, hidden, on, text, window};

struct Lab {
    specimen: Specimen,
    renderer: Renderer,
    canvas: HtmlCanvasElement,
    playing: bool,
    phase: f64,
}

impl Lab {
    fn draw(&mut self, document: &Document, use_phase: bool) {
        if self.canvas.client_width() == 0 {
            return;
        }
        let force = get::<HtmlInputElement>(document, "compression-force").value_as_number()
            * if use_phase {
                (1.0 - self.phase.cos()) * 0.5
            } else {
                1.0
            };
        let modulus = get::<HtmlInputElement>(document, "compression-stiffness").value_as_number();
        let mesh = self.specimen.mesh(force, modulus);
        if self
            .renderer
            .upload_atlas(&[(&mesh, [0.82, 0.49, 0.41])])
            .is_ok()
        {
            self.renderer.atlas(
                canvas_size(&self.canvas),
                Orbit {
                    target: Vec3::ZERO,
                    yaw: -1.02,
                    pitch: 0.42,
                    half_height: 41.0,
                },
                &[true],
                None,
            );
        }
        text(document, "compression-force-out", &format!("{force:.1} N"));
        text(
            document,
            "compression-stiffness-out",
            &format!("{modulus:.0} kPa"),
        );
        text(
            document,
            "compression-result",
            &format!("{:.3} mm", self.specimen.compression_mm(force, modulus)),
        );
    }
}

pub fn listen(document: Document) {
    let lab: Rc<RefCell<Option<Lab>>> = Rc::default();
    let show = get::<HtmlButtonElement>(&document, "open-mechanics");
    let open_document = document.clone();
    let state = lab.clone();
    on(&show, "click", move |_: Event| {
        get::<HtmlDialogElement>(&open_document, "mechanics-dialog")
            .show_modal()
            .ok();
        let mut state = state.borrow_mut();
        if state.is_none() {
            let canvas = get::<HtmlCanvasElement>(&open_document, "mechanics-model");
            *state = Specimen::solve(0.30).ok().and_then(|specimen| {
                create_renderer(&canvas).ok().map(|renderer| Lab {
                    specimen,
                    renderer,
                    canvas,
                    playing: false,
                    phase: 0.0,
                })
            });
        }
        if let Some(lab) = state.as_mut() {
            lab.draw(&open_document, false);
        } else {
            hidden(&open_document, "mechanics-status", false);
            text(
                &open_document,
                "mechanics-status",
                "The mechanics lab needs a working solver and WebGL 2.",
            );
        }
    });
    for id in ["compression-force", "compression-stiffness"] {
        let state = lab.clone();
        let document = document.clone();
        on(
            &get::<HtmlInputElement>(&document, id),
            "input",
            move |_: Event| {
                if let Some(lab) = state.borrow_mut().as_mut() {
                    lab.draw(&document, lab.playing);
                }
            },
        );
    }
    let play = get::<HtmlButtonElement>(&document, "play-load");
    let change = document.clone();
    let state = lab.clone();
    on(&play.clone(), "click", move |_: Event| {
        if let Some(lab) = state.borrow_mut().as_mut() {
            lab.playing = !lab.playing;
            play.set_text_content(Some(if lab.playing {
                "Pause load"
            } else {
                "Cycle the load"
            }));
            play.set_attribute("aria-pressed", if lab.playing { "true" } else { "false" })
                .ok();
            lab.draw(&change, lab.playing);
        }
    });
    let state = lab.clone();
    let timer_document = document.clone();
    let timer = Closure::<dyn FnMut()>::new(move || {
        if let Some(lab) = state.borrow_mut().as_mut() {
            if lab.playing && lab.canvas.client_width() > 0 {
                lab.phase = (lab.phase + 0.12) % std::f64::consts::TAU;
                lab.draw(&timer_document, true);
            }
        }
    });
    window()
        .set_interval_with_callback_and_timeout_and_arguments_0(timer.as_ref().unchecked_ref(), 50)
        .ok();
    timer.forget();
    let canvas = get::<HtmlCanvasElement>(&document, "mechanics-model");
    let resize = Closure::<dyn FnMut(js_sys::Array, ResizeObserver)>::new(move |_, _| {
        if let Some(lab) = lab.borrow_mut().as_mut() {
            lab.draw(&document, lab.playing);
        }
    });
    if let Ok(observer) = ResizeObserver::new(resize.as_ref().unchecked_ref()) {
        observer.observe(&canvas);
        resize.forget();
    }
}
