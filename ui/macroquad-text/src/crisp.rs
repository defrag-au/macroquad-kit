//! How text meets the pixel grid: [`TextRendering`].
//!
//! macroquad places glyphs wherever the arithmetic puts them and samples its
//! glyph atlas bilinearly, so a run whose baseline lands at y = 203.4 device
//! pixels has every horizontal stroke smeared across two rows; and it blends a
//! glyph's coverage as plain alpha, which leaves light text on a dark ground
//! thinner and greyer than a browser draws the same font. Together they are
//! the "soft" look of canvas text beside a page's own.
//!
//! [`TextRendering::Crisp`] answers both, for an app whose text sits still:
//! each run's baseline and start are snapped to whole device pixels, and the
//! glyphs are drawn through a shader that lifts their edge coverage the way a
//! browser's text contrast does. [`TextRendering::Smooth`] (the default) is
//! macroquad's own, for text that moves: snapped, a line drifting across the
//! screen would step a pixel at a time.

use std::cell::{Cell, OnceCell};

use macroquad::miniquad::{BlendFactor, BlendState, BlendValue, Equation, PipelineParams};
use macroquad::prelude::*;

/// How text is placed on the pixel grid and blended. See the [module docs](self).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TextRendering {
    /// Where the arithmetic puts it, blended as plain alpha: for text that
    /// moves or scales.
    #[default]
    Smooth,
    /// Snapped to whole device pixels, with its edge coverage lifted: for an
    /// app's text, which sits still.
    Crisp,
}

thread_local! {
    static MODE: Cell<TextRendering> = const { Cell::new(TextRendering::Smooth) };
    /// Made on the first crisp run: a material needs the window.
    static CONTRAST: OnceCell<Option<Material>> = const { OnceCell::new() };
}

/// Draw every run from now on this way. Call once, before the first frame.
pub fn set_text_rendering(mode: TextRendering) {
    MODE.with(|m| m.set(mode));
}

pub fn text_rendering() -> TextRendering {
    MODE.with(Cell::get)
}

/// `at` on the device pixel grid, at `k` device pixels per unit, when
/// rendering crisply; else as it is. Only a run drawn at its own size is
/// snapped: one being scaled is moving, and steps would show.
pub(crate) fn place(at: Vec2, k: f32, scale: f32) -> Vec2 {
    match (text_rendering(), scale == 1.0) {
        (TextRendering::Crisp, true) => (at * k).round() / k,
        _ => at,
    }
}

/// Run `draw` with the glyphs' coverage lifted, when rendering crisply.
pub(crate) fn with_contrast(draw: impl FnOnce()) {
    if text_rendering() != TextRendering::Crisp {
        draw();
        return;
    }
    let used = CONTRAST.with(|c| {
        let Some(m) = c.get_or_init(load) else {
            return false;
        };
        gl_use_material(m);
        true
    });
    draw();
    if used {
        gl_use_default_material();
    }
}

const VERTEX: &str = r#"#version 100
attribute vec3 position;
attribute vec2 texcoord;
attribute vec4 color0;

varying lowp vec2 uv;
varying lowp vec4 color;

uniform mat4 Model;
uniform mat4 Projection;

void main() {
    gl_Position = Projection * Model * vec4(position, 1);
    color = color0 / 255.0;
    uv = texcoord;
}"#;

// The atlas holds coverage in alpha. A curve under 1 lifts the partly
// covered edge pixels toward the stroke's own colour, as a browser's text
// contrast does; full and empty pixels are left alone.
const FRAGMENT: &str = r#"#version 100
precision mediump float;

varying lowp vec2 uv;
varying lowp vec4 color;

uniform sampler2D Texture;

void main() {
    vec4 t = texture2D(Texture, uv);
    float a = pow(t.a, 0.78);
    gl_FragColor = vec4(color.rgb * t.rgb, color.a * a);
}"#;

fn load() -> Option<Material> {
    let made = load_material(
        ShaderSource::Glsl {
            vertex: VERTEX,
            fragment: FRAGMENT,
        },
        MaterialParams {
            pipeline_params: PipelineParams {
                color_blend: Some(BlendState::new(
                    Equation::Add,
                    BlendFactor::Value(BlendValue::SourceAlpha),
                    BlendFactor::OneMinusValue(BlendValue::SourceAlpha),
                )),
                ..Default::default()
            },
            ..Default::default()
        },
    );
    match made {
        Ok(m) => Some(m),
        Err(e) => {
            eprintln!("macroquad-text: text contrast shader unavailable ({e:?}); drawn plain");
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crisp_text_lands_on_whole_device_pixels_and_smooth_where_it_is() {
        let at = vec2(10.3, 203.4 / 3.0);
        set_text_rendering(TextRendering::Smooth);
        assert_eq!(place(at, 3.0, 1.0), at);
        set_text_rendering(TextRendering::Crisp);
        let p = place(at, 3.0, 1.0) * 3.0;
        assert_eq!(p, p.round(), "on the grid at 3x: {p:?}");
        assert_eq!(place(at, 3.0, 1.2), at, "a run being scaled is moving");
        set_text_rendering(TextRendering::Smooth);
    }
}
