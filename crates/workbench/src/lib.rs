#![cfg(target_arch = "wasm32")]

#[path = "../../viewer/src/atlas.rs"]
mod atlas;
#[path = "../../viewer/src/mechanics.rs"]
mod mechanics;
#[path = "../../viewer/src/printing.rs"]
mod printing;
mod review;
#[path = "../../viewer/src/scan.rs"]
mod scan;

use std::{cell::RefCell, rc::Rc};

use glam::{Vec2, Vec3};
use lupa_case::{Demo, Plane, Slice, section};
use lupa_render::{Orbit, Renderer, Scene, raycast};
use serde::Deserialize;
use wasm_bindgen::{JsCast, closure::Closure, prelude::*};
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::{
    Document, Event, HtmlAnchorElement, HtmlButtonElement, HtmlCanvasElement, HtmlDialogElement,
    HtmlElement, HtmlInputElement, HtmlSelectElement, KeyboardEvent, PointerEvent, ResizeObserver,
    Response, WebGl2RenderingContext, WheelEvent,
};

const STEPS: [(&str, &str); 3] = [
    ("Where it is", ""),
    (
        "Why it matters",
        "The growth is close to the brain. Where it sits helps the care team decide what to check. They also ask how you feel and examine you.",
    ),
    (
        "What happens next",
        "Ask what the scan shows, what still needs checking, and when you’ll talk again. Try pointing to the growth and explaining where it is in your own words.",
    ),
];

type Shared = Rc<RefCell<Workspace>>;

#[derive(Clone, Deserialize)]
struct CaseEntry {
    id: String,
    name: String,
    title: String,
    folder: String,
    practice_chart: Option<review::PracticeChart>,
    significance: Option<String>,
    next: Option<String>,
}

struct LoadedCase {
    demo: Demo,
    revision: String,
}

impl LoadedCase {
    fn decode([metadata, volume, brain, finding]: [&[u8]; 4]) -> Result<Self, String> {
        let demo = Demo::decode(metadata, volume, brain, finding)?;
        let revision = lupa_desktop_review::revision([metadata, volume, brain, finding]);
        Ok(Self { demo, revision })
    }
}

struct Drag {
    start: Vec2,
    last: Vec2,
    moved: bool,
}

struct Workspace {
    document: Document,
    demo: Demo,
    model: HtmlCanvasElement,
    mri: HtmlCanvasElement,
    mri_buffer: HtmlCanvasElement,
    preview: HtmlCanvasElement,
    live_canvas: HtmlCanvasElement,
    renderer: Option<Renderer>,
    print_renderer: Option<Renderer>,
    live_renderer: Option<Renderer>,
    live_key: Option<(Plane, usize, bool)>,
    live_pose: Option<Orbit>,
    print_section: Option<section::Section>,
    cases: Vec<CaseEntry>,
    case: CaseEntry,
    orbit: Orbit,
    plane: Plane,
    point: [usize; 3],
    step: usize,
    mark_point: bool,
    drag: Option<Drag>,
    playing: bool,
    review: review::Session,
}

pub(crate) fn get<T: JsCast>(document: &Document, id: &str) -> T {
    document
        .get_element_by_id(id)
        .expect("known UI element")
        .unchecked_into()
}

pub(crate) fn text(document: &Document, id: &str, content: &str) {
    get::<web_sys::Element>(document, id).set_text_content(Some(content));
}

pub(crate) fn hidden(document: &Document, id: &str, value: bool) {
    get::<web_sys::HtmlElement>(document, id).set_hidden(value);
}

pub(crate) fn enabled(document: &Document, id: &str, value: bool) {
    get::<HtmlButtonElement>(document, id).set_disabled(!value);
}

pub(crate) fn on<E: JsCast + 'static>(
    target: &web_sys::EventTarget,
    event: &str,
    mut callback: impl FnMut(E) + 'static,
) {
    let callback =
        Closure::<dyn FnMut(Event)>::new(move |event: Event| callback(event.unchecked_into::<E>()));
    target
        .add_event_listener_with_callback(event, callback.as_ref().unchecked_ref())
        .unwrap();
    callback.forget();
}

fn app_event<E: JsCast + 'static>(
    app: &Shared,
    id: &str,
    event: &str,
    mut callback: impl FnMut(&mut Workspace, E) + 'static,
) {
    let element = get::<web_sys::Element>(&app.borrow().document, id);
    let app = app.clone();
    on(&element, event, move |event| {
        callback(&mut app.borrow_mut(), event)
    });
}

fn button(app: &Shared, id: &str, mut callback: impl FnMut(&mut Workspace) + 'static) {
    app_event(app, id, "click", move |workspace, _: Event| {
        callback(workspace)
    });
}

fn window() -> web_sys::Window {
    web_sys::window().expect("workbench window")
}

pub(crate) async fn asset(path: &str) -> Result<Vec<u8>, JsValue> {
    let response = JsFuture::from(window().fetch_with_str(path))
        .await?
        .dyn_into::<Response>()?;
    if !response.ok() {
        return Err(JsValue::from_str("One of the demo case files is missing."));
    }
    let buffer = JsFuture::from(response.array_buffer()?).await?;
    Ok(js_sys::Uint8Array::new(&buffer).to_vec())
}

async fn load(entry: &CaseEntry) -> Result<LoadedCase, JsValue> {
    let paths = ["demo.json", "volume.gz", "brain.gz", "finding.gz"]
        .map(|name| format!("/{}/{name}", entry.folder));
    let (metadata, volume, brain, finding) = futures_util::try_join!(
        asset(&paths[0]),
        asset(&paths[1]),
        asset(&paths[2]),
        asset(&paths[3]),
    )?;
    LoadedCase::decode([&metadata, &volume, &brain, &finding])
        .map_err(|error| JsValue::from_str(&error))
}

fn create_renderer(canvas: &HtmlCanvasElement) -> Result<Renderer, String> {
    let context = canvas
        .get_context("webgl2")
        .ok()
        .flatten()
        .and_then(|value| value.dyn_into::<WebGl2RenderingContext>().ok())
        .ok_or("WebGL 2 is unavailable.")?;
    Renderer::new(glow::Context::from_webgl2_context(context))
}

pub(crate) fn canvas_size(canvas: &HtmlCanvasElement) -> [u32; 2] {
    let dpr = window().device_pixel_ratio().clamp(1.0, 2.0);
    let width = (f64::from(canvas.client_width()).max(1.0) * dpr).round() as u32;
    let height = (f64::from(canvas.client_height()).max(1.0) * dpr).round() as u32;
    if canvas.width() != width {
        canvas.set_width(width);
    }
    if canvas.height() != height {
        canvas.set_height(height);
    }
    [width, height]
}

impl Workspace {
    fn new(
        document: Document,
        loaded: LoadedCase,
        cases: Vec<CaseEntry>,
        review_token: String,
    ) -> Self {
        let LoadedCase { demo, revision } = loaded;
        let model = get(&document, "model");
        let renderer = create_renderer(&model)
            .and_then(|mut renderer| {
                renderer.upload_anatomy(&demo.brain, &demo.finding)?;
                Ok(renderer)
            })
            .ok();
        let orbit = Self::pose(&demo, false);
        let point = demo.metadata.finding;
        let live_canvas = get(&document, "live-section");
        let live_renderer = create_renderer(&live_canvas).ok();
        let case = cases[0].clone();
        let mut review = review::Session::new(review_token);
        review.select(&demo, &case, revision);
        Self {
            model,
            renderer,
            demo,
            orbit,
            point,
            mri: get(&document, "mri"),
            mri_buffer: document.create_element("canvas").unwrap().unchecked_into(),
            preview: get(&document, "section-model"),
            print_renderer: None,
            print_section: None,
            live_canvas,
            live_renderer,
            live_pose: None,
            live_key: None,
            cases,
            case,
            playing: false,
            plane: Plane::Axial,
            step: 0,
            mark_point: false,
            drag: None,
            review,
            document,
        }
    }

    fn pose(demo: &Demo, focused: bool) -> Orbit {
        let meta = &demo.metadata;
        let center = Vec3::from_array(meta.model_center_mm);
        let finding = Vec3::from_array(meta.grid.voxel_to_world(meta.finding));
        let relative = finding - center;
        let side = if relative.x >= 0.0 { 1.0 } else { -1.0 };
        let front = (relative.y / 62.0).clamp(-1.20, 1.20);
        let yaw = if side > 0.0 {
            front
        } else {
            std::f32::consts::PI - front
        };
        let extent = Vec3::from_array(meta.model_extent_mm);
        Orbit {
            target: if focused {
                center.lerp(finding, 0.63)
            } else {
                center
            },
            yaw,
            pitch: if focused { 0.37 } else { 0.20 },
            half_height: if focused {
                extent.max_element() * 0.34
            } else {
                extent.y.max(extent.z) * 0.55
            },
        }
    }

    fn checked(&self, id: &str) -> bool {
        get::<HtmlInputElement>(&self.document, id).checked()
    }

    fn visibility(&self) -> f32 {
        if !self.checked("show-brain") {
            0.0
        } else if self.step == 1 {
            0.32
        } else if self.checked("show-finding") {
            0.76
        } else {
            1.0
        }
    }

    fn show_model(&self) {
        if !self.review_allows_presentation() {
            return;
        }
        let Some(renderer) = &self.renderer else {
            return;
        };
        let size = canvas_size(&self.model);
        let meta = &self.demo.metadata;
        let point = Vec3::from_array(meta.grid.voxel_to_world(self.point));
        let axis = self.plane.normal();
        renderer.anatomy(
            size,
            Scene {
                brain_opacity: self.visibility(),
                show_finding: self.checked("show-finding"),
                plane: self.checked("show-plane").then_some((axis, point[axis])),
                cutaway: self.checked("cutaway").then_some((axis, point[axis])),
                center: Vec3::from_array(meta.model_center_mm),
                extent: Vec3::from_array(meta.model_extent_mm),
                marker: self.mark_point.then_some(point),
                orbit: &self.orbit,
            },
        );
        let aspect = size[0] as f32 / size[1] as f32;
        let axes = [Vec3::X, -Vec3::X, Vec3::Y, -Vec3::Y, Vec3::Z, -Vec3::Z];
        let ids = [
            "orient-r", "orient-l", "orient-a", "orient-p", "orient-s", "orient-i",
        ];
        let mut placements: Vec<Vec2> = Vec::new();
        for (axis, id) in axes.into_iter().zip(ids) {
            let on_screen = self.orbit.view().transform_vector3(axis).truncate();
            let label = get::<web_sys::HtmlElement>(&self.document, id);
            let point = (on_screen / Vec2::new(aspect, 1.0)).normalize_or_zero();
            let point = point / point.abs().max_element().max(0.01);
            let visible = on_screen.length() > 0.50
                && placements.iter().all(|other| other.distance(point) > 0.18);
            label.set_hidden(!visible);
            if visible {
                placements.push(point);
                label
                    .style()
                    .set_property("left", &format!("{}%", 50.0 + point.x * 46.0))
                    .ok();
                label
                    .style()
                    .set_property("top", &format!("{}%", 50.0 - point.y * 44.0))
                    .ok();
            }
        }
    }

    fn show_scan(&self) -> bool {
        if get::<HtmlElement>(&self.document, "workspace").hidden() {
            return false;
        }
        let grid = self.demo.metadata.grid;
        let index = self.point[self.plane.normal()];
        let slice = self.demo.slice(self.plane, index);
        let outline = self.checked("show-finding") && self.review.can_show_outline();
        self.mri
            .set_attribute(
                "aria-label",
                if outline {
                    "MRI slice with the finding outline and a linked crosshair."
                } else {
                    "MRI slice with a linked crosshair."
                },
            )
            .ok();
        scan::render(
            &self.mri,
            &self.mri_buffer,
            &slice,
            grid.voxel_to_pixel(self.plane, self.point),
            outline,
        )
        .is_ok()
            && outline
            && slice.finding.iter().any(|&voxel| voxel != 0)
    }

    fn draw_live(&self) {
        if !self.review_allows_presentation() {
            return;
        }
        if let (Some(renderer), Some(orbit)) = (&self.live_renderer, self.live_pose) {
            renderer.print_preview(canvas_size(&self.live_canvas), orbit);
        }
    }

    fn update_live(&mut self) {
        if !self.review_allows_presentation()
            || !get::<HtmlElement>(&self.document, "section-tools").has_attribute("open")
        {
            return;
        }
        let index = self.point[self.plane.normal()];
        let key = (self.plane, index, self.checked("show-finding"));
        if self.live_key == Some(key) {
            return;
        }
        self.live_key = Some(key);
        self.live_pose = None;
        let Some(renderer) = &mut self.live_renderer else {
            hidden(&self.document, "live-section-message", false);
            text(
                &self.document,
                "live-section-message",
                "The color section needs WebGL 2. Source MRI is available in the workbench.",
            );
            return;
        };
        let mut slice = display_slice(self.demo.slice(self.plane, index));
        if !key.2 {
            slice.finding.fill(0);
        }
        let mesh = section::build(&slice);
        if mesh.positions.is_empty() {
            hidden(&self.document, "live-section", true);
            hidden(&self.document, "live-section-message", false);
            text(
                &self.document,
                "live-section-message",
                "The selected section is outside the scan’s anatomy.",
            );
        } else if renderer.upload_section(&mesh, Some(&slice)).is_ok() {
            let field = (slice.width as f32 * slice.spacing_mm[0])
                .max(slice.height as f32 * slice.spacing_mm[1]);
            self.live_pose = Some(Orbit {
                target: Vec3::new(0.0, 0.0, 1.5),
                yaw: -1.43,
                pitch: 1.16,
                half_height: field * 0.50,
            });
            hidden(&self.document, "live-section", false);
            hidden(&self.document, "live-section-message", true);
            self.draw_live();
        }
    }

    fn sync_position(&mut self) {
        let grid = self.demo.metadata.grid;
        let axis = self.plane.normal();
        let index = self.point[axis];
        let count = grid.dimensions[axis];
        let input = get::<HtmlInputElement>(&self.document, "clinical-slice");
        input.set_max(&count.to_string());
        input.set_value(&(index + 1).to_string());
        input
            .set_attribute(
                "aria-valuetext",
                &format!("{} slice {} of {count}", self.plane.name(), index + 1),
            )
            .ok();
        let [x, y, z] = grid.voxel_to_ras(self.point);
        let direction = ["R", "A", "S"][axis];
        let coordinate = [x, y, z][axis];
        text(
            &self.document,
            "source-position",
            &format!("{} / {count} · {direction} {coordinate:.2} mm", index + 1),
        );
        enabled(&self.document, "previous-slice", index > 0);
        enabled(&self.document, "next-slice", index + 1 < count);
        for (id, plane) in ["axial", "coronal", "sagittal"].iter().zip(Plane::ALL) {
            get::<HtmlButtonElement>(&self.document, id)
                .set_attribute(
                    "aria-pressed",
                    if self.plane == plane { "true" } else { "false" },
                )
                .ok();
        }
        for (id, value) in ["scan-top", "scan-right", "scan-bottom", "scan-left"]
            .into_iter()
            .zip(self.plane.edges())
        {
            text(&self.document, id, value);
        }
        text(
            &self.document,
            "data-point",
            &format!(
                "{} slice {} of {count} · RAS {x:.1}, {y:.1}, {z:.1} mm",
                self.plane.name(),
                index + 1,
            ),
        );
        if self.show_scan() {
            self.inspect_visible_plane();
        }
        self.show_model();
        self.update_live();
    }

    fn set_playing(&mut self, playing: bool) {
        self.playing = playing;
        text(
            &self.document,
            "play-sections",
            if playing { "Pause" } else { "Play sections" },
        );
        get::<HtmlButtonElement>(&self.document, "play-sections")
            .set_attribute("aria-pressed", if playing { "true" } else { "false" })
            .ok();
    }

    fn shift_slice(&mut self, shift: isize) {
        let axis = self.plane.normal();
        self.point[axis] = self.point[axis]
            .saturating_add_signed(shift)
            .min(self.demo.metadata.grid.dimensions[axis] - 1);
        self.sync_position();
    }

    fn set_step(&mut self, step: usize) {
        self.set_playing(false);
        self.step = step;
        self.orbit = Self::pose(&self.demo, step == 1);
        self.plane = Plane::Axial;
        self.point = self.demo.metadata.finding;
        self.mark_point = false;
        for id in ["show-brain", "show-finding", "show-plane"] {
            get::<HtmlInputElement>(&self.document, id).set_checked(true);
        }
        get::<HtmlInputElement>(&self.document, "cutaway").set_checked(false);
        for i in 0..STEPS.len() {
            let button = get::<HtmlButtonElement>(&self.document, &format!("step-{i}"));
            if i == step {
                button.set_attribute("aria-current", "step").ok();
            } else {
                button.remove_attribute("aria-current").ok();
            }
        }
        let copy = match step {
            0 => &self.demo.metadata.overview,
            1 => self.case.significance.as_deref().unwrap_or(STEPS[step].1),
            _ => self.case.next.as_deref().unwrap_or(STEPS[step].1),
        };
        text(&self.document, "step-title", STEPS[step].0);
        text(&self.document, "step-text", copy);
        text(
            &self.document,
            "guide-next",
            if step == 2 { "Start over" } else { "Next" },
        );
        enabled(&self.document, "guide-back", step > 0);
        self.sync_position();
    }

    fn set_clinician_details(&self) {
        let meta = &self.demo.metadata;
        let source = &meta.provenance;
        let link = get::<HtmlAnchorElement>(&self.document, "data-source");
        if web_sys::Url::new(&source.url)
            .ok()
            .is_some_and(|url| matches!(url.protocol().as_str(), "http:" | "https:"))
        {
            link.set_href(&source.url);
        } else {
            link.remove_attribute("href").ok();
        }
        link.set_text_content(Some(&source.collection));
        text(
            &self.document,
            "data-case",
            &format!("{} · {}", source.case_label, source.licence),
        );
        let [x, y, z] = meta.grid.dimensions;
        let [a, b, c] = meta.grid.spacing_mm;
        text(
            &self.document,
            "data-grid",
            &format!(
                "{} · {x} × {y} × {z} voxels · {a:.2} × {b:.2} × {c:.2} mm · {}",
                source.sequence, source.space
            ),
        );
        text(&self.document, "data-mask", &source.segmentation);
        let [x, y, z] = meta.finding_extent_mm;
        text(
            &self.document,
            "data-volume",
            &format!(
                "{:.1} mL from the label voxels · Bounding dimensions {x:.1} × {y:.1} × {z:.1} mm (R–L, A–P, I–S)",
                meta.finding_volume_ml,
            ),
        );
        text(&self.document, "data-preparation", &source.preparation);
        self.set_review_source();
    }

    fn set_model_controls(&self) {
        let can_present = self.review_allows_presentation();
        let available = can_present && self.renderer.is_some();
        hidden(&self.document, "no-webgl", available || !can_present);
        for id in [
            "model",
            "model-orientation",
            "model-hint",
            "model-layers",
            "reset-view",
        ] {
            hidden(&self.document, id, !available);
        }
    }

    fn set_case_loading(&mut self, loading: bool) {
        if loading {
            self.set_playing(false);
        }
        get::<HtmlSelectElement>(&self.document, "case-list").set_disabled(loading);
        enabled(&self.document, "open-clinician", !loading);
        hidden(&self.document, "case-summary", loading);
        hidden(&self.document, "case-status", !loading);
        if loading {
            for id in ["clinician-dialog", "print-dialog"] {
                get::<HtmlDialogElement>(&self.document, id).close();
            }
            self.clear_appointment("");
        } else {
            self.sync_review();
        }
    }

    fn open_case(&mut self, loaded: LoadedCase, entry: CaseEntry) {
        let LoadedCase { demo, revision } = loaded;
        if let Some(renderer) = self.renderer.as_mut() {
            if renderer.upload_anatomy(&demo.brain, &demo.finding).is_err() {
                self.renderer = None;
            }
        }
        self.demo = demo;
        self.case = entry;
        self.review.select(&self.demo, &self.case, revision);
        self.live_key = None;
        self.set_model_controls();
        self.set_clinician_details();
        text(&self.document, "case-title", &self.case.title);
        self.set_case_loading(false);
        self.set_step(0);
    }

    fn select_model(&mut self, client: Vec2) {
        if !self.review_allows_presentation() {
            return;
        }
        let rect = self.model.get_bounding_client_rect();
        if self.renderer.is_none() || rect.width() == 0.0 || rect.height() == 0.0 {
            return;
        }
        let uv = (client - Vec2::new(rect.left() as f32, rect.top() as f32))
            / Vec2::new(rect.width() as f32, rect.height() as f32);
        let aspect = (rect.width() / rect.height()) as f32;
        let (origin, direction) = self
            .orbit
            .fit(aspect)
            .ray(aspect, Vec2::new(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0));
        let axis = self.plane.normal();
        let intersection = self.demo.metadata.grid.voxel_to_world(self.point)[axis];
        let cut = self.checked("cutaway").then_some((
            axis,
            intersection,
            if self.orbit.direction()[axis] >= 0.0 {
                1.0
            } else {
                -1.0
            },
        ));
        let brain = if self.visibility() > 0.0 {
            raycast(&self.demo.brain, origin, direction, cut)
        } else {
            None
        };
        let finding = if self.checked("show-finding") {
            raycast(&self.demo.finding, origin, direction, cut)
        } else {
            None
        };
        let hit = match (brain, finding) {
            (Some(a), Some(b)) if self.visibility() >= 1.0 => Some(a.min(b)),
            (a, b) => b.or(a),
        };
        if let Some(distance) = hit {
            self.point = self
                .demo
                .metadata
                .grid
                .world_to_voxel((origin + direction * distance).to_array());
            self.mark_point = true;
            self.sync_position();
        }
    }

    fn prepare_section(&mut self) {
        if !self.review_allows_presentation() {
            return;
        }
        self.set_playing(false);
        let grid = self.demo.metadata.grid;
        let index = self.point[self.plane.normal()];
        text(&self.document, "print-plane", self.plane.name());
        text(
            &self.document,
            "print-slice",
            &format!(
                "Slice {} / {}",
                index + 1,
                grid.dimensions[self.plane.normal()]
            ),
        );
        let dialog = get::<HtmlDialogElement>(&self.document, "print-dialog");
        if !dialog.open() {
            dialog.show_modal().ok();
        }
        let section = section::build(&self.demo.slice(self.plane, index));
        let has_geometry = !section.positions.is_empty();
        enabled(&self.document, "download-stl", has_geometry);
        self.print_section = None;
        if !has_geometry {
            hidden(&self.document, "section-model", true);
            hidden(&self.document, "section-message", false);
            text(
                &self.document,
                "section-message",
                "This slice has no brain or finding to print.",
            );
            return;
        }
        self.print_section = Some(section);
        hidden(&self.document, "section-model", false);
        if self.print_renderer.is_none() {
            self.print_renderer = create_renderer(&self.preview).ok();
        }
        let section = self.print_section.as_ref().unwrap();
        let has_preview = self
            .print_renderer
            .as_mut()
            .is_some_and(|renderer| renderer.upload_section(section, None).is_ok());
        hidden(&self.document, "section-message", has_preview);
        if has_preview {
            self.show_section();
        } else {
            text(
                &self.document,
                "section-message",
                "The STL is ready to download. The 3D preview needs WebGL 2.",
            );
        }
    }

    fn show_section(&self) {
        let (Some(renderer), Some(section)) = (&self.print_renderer, &self.print_section) else {
            return;
        };
        if self.preview.client_width() <= 0 {
            return;
        }
        renderer.print_preview(canvas_size(&self.preview), section_pose(section));
    }

    fn download_section(&self) {
        if !self.review_allows_presentation() {
            return;
        }
        let Some(section) = &self.print_section else {
            return;
        };
        let Ok(stl) = section.stl() else {
            text(
                &self.document,
                "section-message",
                "The STL could not be generated for this section.",
            );
            return;
        };
        let bytes: JsValue = js_sys::Uint8Array::from(stl.as_slice()).into();
        let parts = js_sys::Array::of1(&bytes);
        let properties = web_sys::BlobPropertyBag::new();
        properties.set_type("model/stl");
        let blob =
            web_sys::Blob::new_with_u8_array_sequence_and_options(&parts, &properties).unwrap();
        let url = web_sys::Url::create_object_url_with_blob(&blob).unwrap();
        let link = self
            .document
            .create_element("a")
            .unwrap()
            .unchecked_into::<HtmlAnchorElement>();
        link.set_href(&url);
        link.set_download(&format!(
            "lupaframe-{}-{:03}.stl",
            self.plane.name().to_lowercase(),
            self.point[self.plane.normal()] + 1
        ));
        link.click();
        let revoke = Closure::once_into_js(move || {
            web_sys::Url::revoke_object_url(&url).ok();
        });
        window()
            .set_timeout_with_callback_and_timeout_and_arguments_0(revoke.unchecked_ref(), 1000)
            .ok();
    }
}

fn section_pose(section: &section::Section) -> Orbit {
    let mut lo = Vec3::splat(f32::INFINITY);
    let mut hi = Vec3::splat(f32::NEG_INFINITY);
    for &vertex in &section.positions {
        let vertex = Vec3::from_array(vertex);
        lo = lo.min(vertex);
        hi = hi.max(vertex);
    }
    Orbit {
        target: (hi + lo) * 0.5,
        yaw: -1.43,
        pitch: 1.16,
        half_height: (hi - lo).max_element() * 0.59,
    }
}

fn display_slice(slice: Slice) -> Slice {
    if slice.width.max(slice.height) <= 180 {
        return slice;
    }
    let width = slice.width / 2;
    let height = slice.height / 2;
    let mut display = Slice {
        width,
        height,
        spacing_mm: slice.spacing_mm.map(|s| s * 2.0),
        intensity: Vec::with_capacity(width * height),
        brain: Vec::with_capacity(width * height),
        finding: Vec::with_capacity(width * height),
    };
    for y in 0..height {
        for x in 0..width {
            let a = y * 2 * slice.width + x * 2;
            let pixels = [a, a + 1, a + slice.width, a + slice.width + 1];
            display.intensity.push(
                (pixels
                    .iter()
                    .map(|&i| u16::from(slice.intensity[i]))
                    .sum::<u16>()
                    / 4) as u8,
            );
            display
                .brain
                .push(u8::from(pixels.iter().any(|&i| slice.brain[i] != 0)));
            display
                .finding
                .push(u8::from(pixels.iter().any(|&i| slice.finding[i] != 0)));
        }
    }
    display
}

fn listen(app: &Shared) {
    let selector = get::<HtmlSelectElement>(&app.borrow().document, "case-list");
    let select_app = app.clone();
    on(&selector.clone(), "change", move |_: Event| {
        if selector.disabled() {
            return;
        }
        let selected = selector.value();
        let previous = select_app.borrow().case.id.clone();
        let Some(entry) = select_app
            .borrow()
            .cases
            .iter()
            .find(|item| item.id == selected)
            .cloned()
        else {
            return;
        };
        if previous == selected {
            return;
        }
        {
            let mut app = select_app.borrow_mut();
            app.set_case_loading(true);
            text(&app.document, "case-status", "Loading the case…");
        }
        let select_app = select_app.clone();
        let selector = selector.clone();
        spawn_local(async move {
            let result = load(&entry).await;
            let mut app = select_app.borrow_mut();
            match result {
                Ok(demo) => {
                    if let Some(local) = app.document.get_element_by_id("local-option") {
                        local.remove();
                    }
                    app.open_case(demo, entry);
                }
                Err(_) => {
                    selector.set_value(&previous);
                    app.set_case_loading(false);
                    app.sync_position();
                    hidden(&app.document, "case-status", false);
                    text(
                        &app.document,
                        "case-status",
                        "This case could not be loaded. Match the previous case again to continue.",
                    );
                }
            }
        });
    });
    let input = get::<HtmlInputElement>(&app.borrow().document, "import-case");
    let local_app = app.clone();
    on(&input.clone(), "change", move |_: Event| {
        if input.disabled()
            || get::<HtmlSelectElement>(&local_app.borrow().document, "case-list").disabled()
        {
            return;
        }
        let Some(files) = input.files() else {
            return;
        };
        let files: Vec<_> = (0..files.length())
            .filter_map(|index| files.get(index))
            .collect();
        if files.is_empty() {
            return;
        }
        input.set_disabled(true);
        {
            let mut app = local_app.borrow_mut();
            app.set_case_loading(true);
            for id in ["case-status", "import-status"] {
                text(&app.document, id, "Reading the case from this computer…");
            }
        }
        let input = input.clone();
        let local_app = local_app.clone();
        spawn_local(async move {
            let result = read_local_case(&files).await;
            let mut app = local_app.borrow_mut();
            input.set_value("");
            input.set_disabled(false);
            match result {
                Ok(demo) => {
                    let select = get::<HtmlSelectElement>(&app.document, "case-list");
                    let option = app
                        .document
                        .get_element_by_id("local-option")
                        .unwrap_or_else(|| {
                            let option = app.document.create_element("option").unwrap();
                            option.set_id("local-option");
                            option.set_attribute("value", "local").ok();
                            option.set_text_content(Some("Local case"));
                            select.append_child(&option).ok();
                            option
                        });
                    select.set_value(&option.get_attribute("value").unwrap());
                    app.open_case(
                        demo,
                        CaseEntry {
                            id: "local".into(),
                            name: "Local case".into(),
                            title: "Local consultation".into(),
                            folder: String::new(),
                            practice_chart: None,
                            significance: None,
                            next: None,
                        },
                    );
                    text(&app.document, "import-status", "Local case loaded.");
                }
                Err(message) => {
                    app.set_case_loading(false);
                    app.sync_position();
                    text(&app.document, "import-status", &message);
                    text(&app.document, "case-status", &message);
                    hidden(&app.document, "case-status", false);
                }
            }
        });
    });
    for (name, plane) in ["axial", "coronal", "sagittal"].into_iter().zip(Plane::ALL) {
        button(app, name, move |app| {
            app.set_playing(false);
            app.plane = plane;
            app.sync_position();
        });
    }
    for (id, shift) in [("previous-slice", -1), ("next-slice", 1)] {
        button(app, id, move |app| {
            app.set_playing(false);
            app.shift_slice(shift);
        });
    }
    for id in ["show-brain", "show-finding", "show-plane", "cutaway"] {
        app_event(app, id, "change", |app, _: Event| app.sync_position());
    }
    app_event(app, "clinical-slice", "input", |app, _: Event| {
        app.set_playing(false);
        let index =
            get::<HtmlInputElement>(&app.document, "clinical-slice").value_as_number() as usize;
        app.point[app.plane.normal()] = index.saturating_sub(1);
        app.sync_position();
    });
    app_event(app, "section-tools", "toggle", |app, _: Event| {
        app.update_live()
    });
    button(app, "finding-to-scan", |app| {
        if !app.review.can_show_outline() {
            return;
        }
        app.set_playing(false);
        app.point = app.demo.metadata.finding;
        app.mark_point = true;
        app.sync_position();
        get::<HtmlElement>(&app.document, "scan-heading")
            .focus()
            .ok();
    });
    button(app, "play-sections", |app| app.set_playing(!app.playing));
    let playing_app = app.clone();
    let advance = Closure::<dyn FnMut()>::new(move || {
        let mut app = playing_app.borrow_mut();
        if app.playing {
            let axis = app.plane.normal();
            let count = app.demo.metadata.grid.dimensions[axis];
            app.point[axis] = (app.point[axis] + (count / 94).max(1)) % count;
            app.sync_position();
        }
    });
    window()
        .set_interval_with_callback_and_timeout_and_arguments_0(
            advance.as_ref().unchecked_ref(),
            165,
        )
        .ok();
    advance.forget();
    for step in 0..3 {
        button(app, &format!("step-{step}"), move |app| app.set_step(step));
    }
    button(app, "guide-back", |app| {
        app.set_step(app.step.saturating_sub(1))
    });
    button(app, "guide-next", |app| app.set_step((app.step + 1) % 3));
    button(app, "reset-view", |app| {
        app.orbit = Workspace::pose(&app.demo, false);
        app.show_model();
    });
    button(app, "open-clinician", |app| {
        app.set_playing(false);
        get::<HtmlDialogElement>(&app.document, "clinician-dialog")
            .show_modal()
            .ok();
    });
    button(app, "open-print", Workspace::prepare_section);
    button(app, "download-stl", |app| app.download_section());

    app_event(app, "mri", "click", |app, event: web_sys::MouseEvent| {
        let rect = app.mri.get_bounding_client_rect();
        let grid = app.demo.metadata.grid;
        let dimensions = grid.plane_size(app.plane);
        let spacing = app.plane.screen_axes().map(|axis| grid.spacing_mm[axis]);
        let fit = scan::fit([rect.width(), rect.height()], dimensions, spacing);
        let u = (f64::from(event.client_x()) - rect.x() - fit[0]) / fit[2];
        let v = (f64::from(event.client_y()) - rect.y() - fit[1]) / fit[3];
        if (0.0..1.0).contains(&u) && (0.0..1.0).contains(&v) {
            app.point = grid.pixel_to_voxel(
                app.plane,
                app.point[app.plane.normal()],
                [
                    (u * dimensions[0] as f64) as usize,
                    (v * dimensions[1] as f64) as usize,
                ],
            );
            app.mark_point = true;
            app.sync_position();
        }
    });

    let pointer =
        |event: &PointerEvent| Vec2::new(event.client_x() as f32, event.client_y() as f32);
    app_event(
        app,
        "model",
        "pointerdown",
        move |app, event: PointerEvent| {
            if !event.is_primary() || event.button() != 0 {
                return;
            }
            let point = pointer(&event);
            app.model.set_pointer_capture(event.pointer_id()).ok();
            app.drag = Some(Drag {
                start: point,
                last: point,
                moved: false,
            });
        },
    );
    app_event(
        app,
        "model",
        "pointermove",
        move |app, event: PointerEvent| {
            if !event.is_primary() {
                return;
            }
            let Some(drag) = &mut app.drag else {
                return;
            };
            let now = pointer(&event);
            if !drag.moved && (now - drag.start).length() < 4.0 {
                return;
            }
            drag.moved = true;
            app.orbit.drag(now - drag.last);
            drag.last = now;
            app.show_model();
        },
    );
    app_event(
        app,
        "model",
        "pointerup",
        move |app, event: PointerEvent| {
            if !event.is_primary() {
                return;
            }
            if app.drag.take().is_some_and(|drag| !drag.moved) {
                app.select_model(pointer(&event));
            }
        },
    );
    app_event(app, "model", "pointercancel", |app, _: PointerEvent| {
        app.drag = None
    });
    app_event(app, "model", "wheel", |app, event: WheelEvent| {
        if app.renderer.is_none() {
            return;
        }
        event.prevent_default();
        app.orbit.zoom(if event.delta_y() > 0.0 {
            1.10
        } else {
            1.0 / 1.10
        });
        app.show_model();
    });
    app_event(app, "model", "keydown", |app, event: KeyboardEvent| {
        match event.key().as_str() {
            "ArrowLeft" => app.orbit.drag(Vec2::new(-15.0, 0.0)),
            "ArrowRight" => app.orbit.drag(Vec2::new(15.0, 0.0)),
            "ArrowUp" => app.orbit.drag(Vec2::new(0.0, -15.0)),
            "ArrowDown" => app.orbit.drag(Vec2::new(0.0, 15.0)),
            "+" | "=" => app.orbit.zoom(0.9),
            "-" => app.orbit.zoom(1.1),
            _ => return,
        }
        event.prevent_default();
        app.show_model();
    });

    let app = app.clone();
    let observer_app = app.clone();
    let resized = Closure::<dyn FnMut(js_sys::Array, ResizeObserver)>::new(move |_, _| {
        let mut app = observer_app.borrow_mut();
        app.show_model();
        if app.show_scan() {
            app.inspect_visible_plane();
        }
        app.show_section();
        app.draw_live();
    });
    if let Ok(observer) = ResizeObserver::new(resized.as_ref().unchecked_ref()) {
        let document = &app.borrow().document;
        for id in ["model", "mri", "section-model", "live-section"] {
            observer.observe(&get::<web_sys::Element>(document, id));
        }
        resized.forget();
    }
}

async fn read_local_case(files: &[web_sys::File]) -> Result<LoadedCase, String> {
    async fn file_bytes(file: &web_sys::File) -> Result<Vec<u8>, String> {
        let buffer = JsFuture::from(file.array_buffer())
            .await
            .map_err(|_| "LupaFrame could not read one of the files.".to_owned())?;
        Ok(js_sys::Uint8Array::new(&buffer).to_vec())
    }
    let loaded = if files.len() == 1 && files[0].name().to_lowercase().ends_with(".lfcase") {
        let bytes = file_bytes(&files[0]).await?;
        if bytes.starts_with(lupa_case::lumbar::MAGIC) {
            return Err("Open lumbar cases in the Mac app to review vertebral numbering.".into());
        }
        if bytes.starts_with(lupa_case::targets::MAGIC) {
            return Err("Open multi-target cases in the Mac app to review each finding.".into());
        }
        LoadedCase {
            demo: Demo::decode_bundle(&bytes)?,
            revision: lupa_desktop_review::bundle_revision(&bytes),
        }
    } else {
        let mut content = Vec::new();
        for name in ["demo.json", "volume.gz", "brain.gz", "finding.gz"] {
            let file = files
                .iter()
                .find(|file| file.name() == name)
                .ok_or_else(|| "Choose all four prepared case files together.".to_owned())?;
            content.push(file_bytes(file).await?);
        }
        LoadedCase::decode([&content[0], &content[1], &content[2], &content[3]])?
    };
    if loaded.demo.metadata.provenance.requires_lumbar_numbering {
        return Err("Open lumbar cases in the Mac app to review vertebral numbering.".into());
    }
    Ok(loaded)
}

#[wasm_bindgen(start)]
pub fn start() {
    console_error_panic_hook::set_once();
    let document = window().document().unwrap();
    let Some(review_token) = review::desktop_token() else {
        text(
            &document,
            "case-status",
            "Open the LupaFrame standalone app to use the workbench.",
        );
        return;
    };
    spawn_local(async move {
        let catalog = match asset("/cases.json").await {
            Ok(bytes) => serde_json::from_slice::<Vec<CaseEntry>>(&bytes).unwrap_or_default(),
            Err(_) => Vec::new(),
        };
        let Some(entry) = catalog.first() else {
            text(
                &document,
                "case-status",
                "The case list could not be loaded.",
            );
            return;
        };
        let Ok(loaded) = load(entry).await else {
            text(
                &document,
                "case-status",
                "The demo scan could not be loaded. Reload to try again.",
            );
            return;
        };
        let select = get::<HtmlSelectElement>(&document, "case-list");
        for item in &catalog {
            let option = document.create_element("option").unwrap();
            option.set_attribute("value", &item.id).ok();
            option.set_text_content(Some(&item.name));
            select.append_child(&option).ok();
        }
        text(&document, "case-title", &entry.title);
        let mut workspace = Workspace::new(document.clone(), loaded, catalog, review_token);
        workspace.set_model_controls();
        workspace.set_clinician_details();
        workspace.set_case_loading(false);
        workspace.set_step(0);
        let workspace = Rc::new(RefCell::new(workspace));
        listen(&workspace);
        review::listen(&workspace);
        printing::listen(document.clone());
        atlas::listen(document.clone());
        mechanics::listen(document);
    });
}
