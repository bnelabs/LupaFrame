use lupa_case::Slice;
use wasm_bindgen::{Clamped, JsCast, JsValue};
use web_sys::{CanvasRenderingContext2d, HtmlCanvasElement, ImageData};

use crate::canvas_size;

pub fn fit([width, height]: [f64; 2], [columns, rows]: [usize; 2], spacing: [f32; 2]) -> [f64; 4] {
    let x = columns as f64 * f64::from(spacing[0]);
    let y = rows as f64 * f64::from(spacing[1]);
    let factor = (width / x).min(height / y) * 0.94;
    let w = x * factor;
    let h = y * factor;
    [(width - w) * 0.5, (height - h) * 0.5, w, h]
}

fn context(canvas: &HtmlCanvasElement) -> Result<CanvasRenderingContext2d, JsValue> {
    Ok(canvas
        .get_context("2d")?
        .ok_or_else(|| JsValue::from_str("Canvas unavailable."))?
        .dyn_into()?)
}

pub fn render(
    canvas: &HtmlCanvasElement,
    buffer: &HtmlCanvasElement,
    slice: &Slice,
    crosshair: [usize; 2],
    show_finding: bool,
) -> Result<(), JsValue> {
    let [width, height] = canvas_size(canvas).map(f64::from);
    let [x, y, w, h] = fit(
        [width, height],
        [slice.width, slice.height],
        slice.spacing_mm,
    );
    let pixels = imaging_pixels(slice, show_finding);
    if buffer.width() != slice.width as u32 {
        buffer.set_width(slice.width as u32);
    }
    if buffer.height() != slice.height as u32 {
        buffer.set_height(slice.height as u32);
    }
    let image = ImageData::new_with_u8_clamped_array_and_sh(
        Clamped(&pixels),
        slice.width as u32,
        slice.height as u32,
    )?;
    context(buffer)?.put_image_data(&image, 0.0, 0.0)?;
    let scan = context(canvas)?;
    scan.set_fill_style_str("#101211");
    scan.fill_rect(0.0, 0.0, width, height);
    scan.set_image_smoothing_enabled(true);
    scan.draw_image_with_html_canvas_element_and_dw_and_dh(buffer, x, y, w, h)?;
    let u = x + (crosshair[0] as f64 + 0.5) / slice.width as f64 * w;
    let v = y + (crosshair[1] as f64 + 0.5) / slice.height as f64 * h;
    let dpr = crate::window().device_pixel_ratio().clamp(1.0, 2.0);
    scan.set_stroke_style_str("rgba(245,255,250,0.63)");
    scan.set_line_width(dpr);
    scan.begin_path();
    scan.move_to(u, y);
    scan.line_to(u, v - 4.0 * dpr);
    scan.move_to(u, v + 4.0 * dpr);
    scan.line_to(u, y + h);
    scan.move_to(x, v);
    scan.line_to(u - 4.0 * dpr, v);
    scan.move_to(u + 4.0 * dpr, v);
    scan.line_to(x + w, v);
    scan.stroke();
    Ok(())
}

fn imaging_pixels(slice: &Slice, show_finding: bool) -> Vec<u8> {
    let mut pixels = Vec::with_capacity(slice.intensity.len() * 4);
    for (i, &value) in slice.intensity.iter().enumerate() {
        if show_finding && slice.finding[i] != 0 {
            let at_edge = i % slice.width == 0
                || (i + 1) % slice.width == 0
                || i < slice.width
                || i + slice.width >= slice.finding.len()
                || [i - 1, i + 1, i - slice.width, i + slice.width]
                    .iter()
                    .any(|&n| slice.finding[n] == 0);
            if at_edge {
                pixels.extend_from_slice(&[250, 141, 119, 255]);
            } else {
                let v = u16::from(value) * 3;
                pixels.extend_from_slice(&[
                    ((v + 236) / 4) as u8,
                    ((v + 105) / 4) as u8,
                    ((v + 87) / 4) as u8,
                    255,
                ]);
            }
        } else {
            pixels.extend_from_slice(&[value, value, value, 255]);
        }
    }
    pixels
}
