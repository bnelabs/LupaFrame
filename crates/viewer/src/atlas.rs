use std::{cell::RefCell, rc::Rc};

use glam::{Vec2, Vec3};
use lupa_case::decode_mesh;
use lupa_render::{Orbit, Renderer};
use serde::Deserialize;
use wasm_bindgen::{JsCast, JsValue, closure::Closure};
use wasm_bindgen_futures::spawn_local;
use web_sys::{
    Document, Event, HtmlButtonElement, HtmlCanvasElement, HtmlDialogElement, HtmlInputElement,
    KeyboardEvent, PointerEvent, ResizeObserver, WheelEvent,
};

use crate::{asset, canvas_size, create_renderer, get, hidden, on, text, window};

#[derive(Deserialize)]
struct Layer {
    name: String,
    file: String,
    color: [f32; 3],
    visible: bool,
}

#[derive(Deserialize)]
struct Manifest {
    layers: Vec<Layer>,
    half_height: f32,
}

struct Atlas {
    renderer: Renderer,
    canvas: HtmlCanvasElement,
    pose: Orbit,
    initial: Orbit,
    visible: Vec<bool>,
    last: Option<Vec2>,
    rotate: bool,
}

impl Atlas {
    fn draw(&self) {
        if self.canvas.client_width() > 0 {
            self.renderer
                .atlas(canvas_size(&self.canvas), self.pose, &self.visible, None);
        }
    }
}

type State = Rc<RefCell<Option<Atlas>>>;

async fn load(document: Document, state: State) -> Result<(), JsValue> {
    let manifest: Manifest = serde_json::from_slice(&asset("/atlas/atlas.json").await?)
        .map_err(|error| JsValue::from_str(&error.to_string()))?;
    let models =
        futures_util::future::try_join_all(manifest.layers.iter().map(|layer| async move {
            let asset = asset(&format!("/atlas/{}", layer.file)).await?;
            decode_mesh(&asset).map_err(|error| JsValue::from_str(&error))
        }))
        .await?;
    let canvas = get::<HtmlCanvasElement>(&document, "atlas-model");
    let mut renderer = create_renderer(&canvas).map_err(|error| JsValue::from_str(&error))?;
    renderer
        .upload_atlas(
            &models
                .iter()
                .zip(&manifest.layers)
                .map(|(mesh, layer)| (mesh, layer.color))
                .collect::<Vec<_>>(),
        )
        .map_err(|error| JsValue::from_str(&error))?;
    let layers = get::<web_sys::Element>(&document, "atlas-layers");
    for (index, layer) in manifest.layers.iter().enumerate() {
        let label = document.create_element("label")?;
        label.set_class_name("atlas-layer");
        let input = document
            .create_element("input")?
            .unchecked_into::<HtmlInputElement>();
        input.set_type("checkbox");
        input.set_checked(layer.visible);
        label.append_child(&input)?;
        let dot = document.create_element("i")?;
        let [r, g, b] = layer.color.map(|v| (v * 255.) as u8);
        dot.set_attribute("style", &format!("background:rgb({r},{g},{b})"))?;
        dot.set_attribute("aria-hidden", "true")?;
        label.append_child(&dot)?;
        let title = document.create_element("span")?;
        title.set_text_content(Some(&layer.name));
        label.append_child(&title)?;
        layers.append_child(&label)?;
        let state = state.clone();
        on(&input.clone(), "change", move |_: Event| {
            if let Some(atlas) = state.borrow_mut().as_mut() {
                atlas.visible[index] = input.checked();
                atlas.draw();
            }
        });
    }
    let pose = Orbit {
        target: Vec3::ZERO,
        yaw: -std::f32::consts::FRAC_PI_2,
        pitch: 0.05,
        half_height: manifest.half_height,
    };
    let atlas = Atlas {
        renderer,
        canvas,
        pose,
        initial: pose,
        visible: manifest.layers.iter().map(|layer| layer.visible).collect(),
        last: None,
        rotate: false,
    };
    hidden(&document, "atlas-status", true);
    hidden(&document, "atlas-layout", false);
    atlas.draw();
    *state.borrow_mut() = Some(atlas);
    Ok(())
}

pub fn listen(document: Document) {
    let state: State = Rc::default();
    let loading = Rc::new(std::cell::Cell::new(false));
    let dialog = get::<HtmlDialogElement>(&document, "atlas-dialog");
    let open = get::<HtmlButtonElement>(&document, "open-atlas");
    let open_document = document.clone();
    let open_state = state.clone();
    on(&open, "click", move |_: Event| {
        dialog.show_modal().ok();
        if let Some(atlas) = open_state.borrow().as_ref() {
            atlas.draw();
            return;
        }
        if loading.replace(true) {
            return;
        }
        text(&open_document, "atlas-status", "Loading reference anatomy…");
        let (document, state, loading) =
            (open_document.clone(), open_state.clone(), loading.clone());
        spawn_local(async move {
            if load(document.clone(), state).await.is_err() {
                text(
                    &document,
                    "atlas-status",
                    "The nerve atlas could not be opened. Check that WebGL 2 is available.",
                );
            }
            loading.set(false);
        });
    });
    let canvas = get::<HtmlCanvasElement>(&document, "atlas-model");
    let pointer =
        |event: &PointerEvent| Vec2::new(event.client_x() as f32, event.client_y() as f32);
    let atlas = state.clone();
    let input_canvas = canvas.clone();
    on(&canvas, "pointerdown", move |event: PointerEvent| {
        if event.is_primary() && event.button() == 0 {
            if let Some(atlas) = atlas.borrow_mut().as_mut() {
                input_canvas.set_pointer_capture(event.pointer_id()).ok();
                atlas.last = Some(pointer(&event));
            }
        }
    });
    let atlas = state.clone();
    on(&canvas, "pointermove", move |event: PointerEvent| {
        if let Some(atlas) = atlas.borrow_mut().as_mut() {
            if event.is_primary() {
                if let Some(last) = atlas.last {
                    let now = pointer(&event);
                    atlas.pose.drag(now - last);
                    atlas.last = Some(now);
                    atlas.draw();
                }
            }
        }
    });
    for event in ["pointerup", "pointercancel"] {
        let atlas = state.clone();
        on(&canvas, event, move |_: Event| {
            if let Some(atlas) = atlas.borrow_mut().as_mut() {
                atlas.last = None;
            }
        });
    }
    let atlas = state.clone();
    on(&canvas, "wheel", move |event: WheelEvent| {
        if let Some(atlas) = atlas.borrow_mut().as_mut() {
            event.prevent_default();
            atlas
                .pose
                .zoom(if event.delta_y() > 0.0 { 1.1 } else { 0.91 });
            atlas.draw();
        }
    });
    let atlas = state.clone();
    on(&canvas, "keydown", move |event: KeyboardEvent| {
        let mut atlas = atlas.borrow_mut();
        let Some(atlas) = atlas.as_mut() else {
            return;
        };
        match event.key().as_str() {
            "ArrowLeft" => atlas.pose.drag(Vec2::new(-16., 0.)),
            "ArrowRight" => atlas.pose.drag(Vec2::new(16., 0.)),
            "ArrowUp" => atlas.pose.drag(Vec2::new(0., -16.)),
            "ArrowDown" => atlas.pose.drag(Vec2::new(0., 16.)),
            "+" | "=" => atlas.pose.zoom(0.91),
            "-" => atlas.pose.zoom(1.1),
            _ => return,
        }
        event.prevent_default();
        atlas.draw();
    });
    let atlas = state.clone();
    on(
        &get::<HtmlButtonElement>(&document, "atlas-reset"),
        "click",
        move |_: Event| {
            if let Some(atlas) = atlas.borrow_mut().as_mut() {
                atlas.pose = atlas.initial;
                atlas.draw();
            }
        },
    );
    let atlas = state.clone();
    let rotate_button = get::<HtmlButtonElement>(&document, "atlas-rotate");
    on(&rotate_button.clone(), "click", move |_: Event| {
        if let Some(atlas) = atlas.borrow_mut().as_mut() {
            atlas.rotate = !atlas.rotate;
            rotate_button.set_text_content(Some(if atlas.rotate {
                "Pause turn"
            } else {
                "Turn model"
            }));
            rotate_button
                .set_attribute("aria-pressed", if atlas.rotate { "true" } else { "false" })
                .ok();
        }
    });
    let atlas = state.clone();
    let timer = Closure::<dyn FnMut()>::new(move || {
        if let Some(atlas) = atlas.borrow_mut().as_mut() {
            if atlas.rotate && atlas.canvas.client_width() > 0 {
                atlas.pose.yaw += 0.014;
                atlas.draw();
            }
        }
    });
    window()
        .set_interval_with_callback_and_timeout_and_arguments_0(timer.as_ref().unchecked_ref(), 32)
        .ok();
    timer.forget();
    let atlas = state.clone();
    let resize = Closure::<dyn FnMut(js_sys::Array, ResizeObserver)>::new(move |_, _| {
        if let Some(atlas) = atlas.borrow().as_ref() {
            atlas.draw();
        }
    });
    if let Ok(observer) = ResizeObserver::new(resize.as_ref().unchecked_ref()) {
        observer.observe(&canvas);
        resize.forget();
    }
}
