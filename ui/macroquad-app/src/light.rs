//! `AppLight` — the app's light, what a shader draws that a flat fill cannot:
//! a backdrop with slow pools of the theme's colours in it, the soft shadow
//! and glow under what is raised or lit, and the sheen a foil card catches.
//!
//! - the **backdrop** ([`AppLight::backdrop`]): the body's ground with two
//!   pools of the theme's cyan and magenta drifting in it, dithered so the
//!   gradient does not band. It fades to the plain ground along its top and
//!   left edges, where the app bar and the navigation rail meet the body in
//!   that same ground: a pool there would show as a seam;
//! - **shadows and glows** ([`AppLight::shadow`], [`AppLight::glow`]) under a
//!   note, a card under the pointer, a picked cell, from the gamekit's
//!   [`Lighting`];
//! - a **sheen** ([`AppLight::sheen`]): the band of light across the art of a
//!   card under the pointer, timed by [`AppLight::sweep`].
//!
//! ```ignore
//! let light = AppLight::new();             // once, after the window exists
//! // each frame, before the body's own content:
//! light.backdrop(layout.body, clock, &p.theme);
//! let r = note_rect(&p, tag, layout.body, &lines, 0.0);
//! note(&p, r, &lines, NoteShadow::Cast(&|r, radius| light.shadow(r, radius, 10.0)));
//! ```
//!
//! Host-owned, as [`Lighting`] is: create one once the window exists and keep
//! it. **One for the app, not one a screen**: it holds three of macroquad's
//! thirty-two pipelines, and making one more than that many panics. **On a
//! backend whose shaders do not compile each of these draws
//! nothing**, says so once on stderr, and the app is the flat one it was;
//! [`AppLight::lit`] tells a host that would rather draw a plain stand-in.
//! The shaders are GLSL 100, which is what WebGL 1 takes.
//!
//! Moved here from the holder app, where it was `Fx`, so every app on the
//! shell is lit the same way.

use macroquad::miniquad::{BlendFactor, BlendState, BlendValue, Equation, PipelineParams};
use macroquad::prelude::*;
use macroquad_gamekit::{Lighting, Pose};
use macroquad_widgets::{Theme, theme::with_alpha};

const VERTEX: &str = r#"#version 100
attribute vec3 position;
attribute vec2 texcoord;

varying mediump vec2 uv;

uniform mat4 Model;
uniform mat4 Projection;

void main() {
    gl_Position = Projection * Model * vec4(position, 1);
    uv = texcoord;
}"#;

// The ground, two gaussian pools of colour drifting slowly across it, and a
// pixel of noise against banding.
const BACKDROP: &str = r#"#version 100
precision mediump float;

varying mediump vec2 uv;

uniform vec2 Size;
uniform float Time;
uniform vec3 Base;
uniform vec3 PoolA;
uniform vec3 PoolB;

float hash(vec2 p) {
    return fract(sin(dot(p, vec2(12.9898, 78.233))) * 43758.5453);
}

void main() {
    float aspect = Size.x / Size.y;
    vec2 q = vec2(uv.x * aspect, uv.y);
    vec2 a = vec2(aspect * (0.22 + 0.05 * sin(Time * 0.11)), 0.30 + 0.05 * cos(Time * 0.13));
    vec2 b = vec2(aspect * (0.88 + 0.05 * cos(Time * 0.09)), 0.70 + 0.06 * sin(Time * 0.07));
    float ga = exp(-dot(q - a, q - a) / 0.20);
    float gb = exp(-dot(q - b, q - b) / 0.28);
    // Nothing at the top and left edges, where the bar and the rail meet
    // the body in the plain ground: a pool there would show as a seam.
    float edge = smoothstep(0.0, 0.14, uv.y) * smoothstep(0.0, 0.10, uv.x);
    vec3 col = Base + (PoolA * ga * 0.11 + PoolB * gb * 0.08) * edge;
    col += (hash(gl_FragCoord.xy) - 0.5) * (1.5 / 255.0) * edge;
    gl_FragColor = vec4(col, 1.0);
}"#;

/// The narrowest body on which the pointer is taken to be a mouse: where a
/// card answers to it (a glow, a sheen, a note that follows it). On a phone
/// the pointer only rests where the last touch was, and lighting that spot
/// would leave one card lit for no reason.
pub const POINTER_W: f32 = 700.0;

/// See the [module docs](self).
pub struct AppLight {
    light: Lighting,
    backdrop: Option<Material>,
    white: Texture2D,
}

impl AppLight {
    /// Compile the shaders. Call it once the window exists.
    pub fn new() -> Self {
        let uniforms = [
            ("Size", UniformType::Float2),
            ("Time", UniformType::Float1),
            ("Base", UniformType::Float3),
            ("PoolA", UniformType::Float3),
            ("PoolB", UniformType::Float3),
        ]
        .into_iter()
        .map(|(name, kind)| UniformDesc::new(name, kind))
        .collect();
        let backdrop = match load_material(
            ShaderSource::Glsl {
                vertex: VERTEX,
                fragment: BACKDROP,
            },
            MaterialParams {
                uniforms,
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
        ) {
            Ok(m) => Some(m),
            Err(e) => {
                eprintln!("macroquad-app: backdrop shader unavailable ({e:?}); drawing none");
                None
            }
        };
        Self {
            light: Lighting::new(),
            backdrop,
            white: Texture2D::from_rgba8(1, 1, &[255, 255, 255, 255]),
        }
    }

    /// Whether every shader loaded on this backend. When it is false some or
    /// all of these calls draw nothing.
    pub fn lit(&self) -> bool {
        self.backdrop.is_some() && self.light.lit()
    }

    /// The page's ground over `area`, at `clock` seconds: the theme's primary
    /// ground with its cyan and magenta pooled in it. Draw it first, over
    /// [`crate::ShellLayout`]'s body; the pools drift with `clock`, so a
    /// capture on a fixed clock is the same picture every run.
    pub fn backdrop(&self, area: Rect, clock: f32, theme: &Theme) {
        let Some(m) = &self.backdrop else { return };
        if area.w <= 0.0 || area.h <= 0.0 {
            return;
        }
        let c = theme.color;
        let rgb = |c: Color| vec3(c.r, c.g, c.b);
        m.set_uniform("Size", vec2(area.w, area.h));
        m.set_uniform("Time", clock);
        m.set_uniform("Base", rgb(c.bg_primary));
        m.set_uniform("PoolA", rgb(c.accent_cyan));
        m.set_uniform("PoolB", rgb(c.accent_magenta));
        gl_use_material(m);
        draw_texture_ex(
            &self.white,
            area.x,
            area.y,
            WHITE,
            DrawTextureParams {
                dest_size: Some(vec2(area.w, area.h)),
                ..Default::default()
            },
        );
        gl_use_default_material();
    }

    /// The shadow something raised over the page casts: `r` with corners of
    /// `radius`, lifted by `lift` points. Draw it before the thing itself.
    pub fn shadow(&self, r: Rect, radius: f32, lift: f32) {
        let pose = Pose::at(r.center() + vec2(0.0, lift * 0.6));
        self.light
            .soft(pose, r.size(), radius, lift * 1.6, with_alpha(BLACK, 0.55));
    }

    /// Light spilling `spread` points from around `r`, in `color`. Draw it
    /// before the thing it is behind.
    pub fn glow(&self, r: Rect, radius: f32, spread: f32, color: Color) {
        self.light
            .soft(Pose::at(r.center()), r.size(), radius, spread, color);
    }

    /// A band of light across `r` at `phase` (0 its top-left corner, 1 its
    /// bottom-right; outside that, off it), at `strength` 0..1. Draw it over
    /// the art; it only ever brightens what is under it.
    pub fn sheen(&self, r: Rect, radius: f32, phase: f32, strength: f32) {
        self.light
            .sheen(Pose::at(r.center()), r.size(), radius, phase, strength);
    }

    /// The sheen's phase at `clock`: one pass in `sweep` seconds out of every
    /// `period`, and off the art for the rest.
    pub fn sweep(clock: f32, period: f32, sweep: f32) -> f32 {
        let t = clock.rem_euclid(period) / sweep;
        -0.3 + t * 1.6
    }
}

impl Default for AppLight {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sweep_crosses_the_art_once_and_then_stays_off_it() {
        // Starts before the top-left corner and ends past the bottom-right.
        assert!(AppLight::sweep(0.0, 6.0, 1.5) < 0.0);
        assert!((AppLight::sweep(0.75, 6.0, 1.5) - 0.5).abs() < 1e-5);
        assert!(AppLight::sweep(1.5, 6.0, 1.5) > 1.0);
        // The rest of the period it is beyond the art, and the next period
        // starts it again.
        assert!(AppLight::sweep(4.0, 6.0, 1.5) > 1.0);
        assert!(AppLight::sweep(6.0, 6.0, 1.5) < 0.0);
    }

    #[test]
    fn the_shaders_are_webgl_1() {
        for source in [VERTEX, BACKDROP] {
            assert!(source.starts_with("#version 100\n"));
        }
    }
}
