//! `RoundedArt` — art cropped to fill a frame and clipped to its rounded
//! corners, plus the rounded outline every card and badge needs.
//!
//! macroquad has no clipping or masking, so a picture in a rounded card frame
//! is either square-cornered or drawn through a shader. [`RoundedArt`] holds
//! that shader: the host creates one after the window exists, keeps it, and
//! draws through it. Where the shader cannot load (a backend without GLSL), it
//! says so once and draws square corners instead, rather than nothing.
//!
//! [`cover_source`] is the crop: the largest part of the image with the
//! frame's shape, centred, so art fills the frame without stretching.

use macroquad::miniquad::{BlendFactor, BlendState, BlendValue, Equation, PipelineParams};
use macroquad::prelude::*;

/// The rounded fills, outlines and clipped art live in the widgets, where the
/// sheet chrome draws with them too; the kit's callers keep reaching them here.
pub use macroquad_widgets::shape::{
    Corners, cover_source, draw_arc, draw_circle, draw_circle_lines, fill_corners, fill_rounded,
    fill_texture_rounded, stroke_rounded,
};

const VERTEX: &str = r#"#version 100
attribute vec3 position;
attribute vec2 texcoord;
attribute vec4 color0;

varying mediump vec2 uv;
varying lowp vec4 color;

uniform mat4 Model;
uniform mat4 Projection;

void main() {
    gl_Position = Projection * Model * vec4(position, 1);
    color = color0 / 255.0;
    uv = texcoord;
}"#;

// The rounded box's signed distance, from the quad's own texture coordinates:
// `Crop` maps the cropped source back to 0..1 across the frame. `Grey` mixes
// the picture's colour towards its luminance, and `Dim` scales it, so a host can
// show a screenshot of an asset as inactive rather than only labelling it.
const FRAGMENT: &str = r#"#version 100
precision mediump float;

varying mediump vec2 uv;
varying lowp vec4 color;

uniform sampler2D Texture;
uniform vec2 Size;
uniform vec4 Radii;
uniform vec4 Crop;
uniform float Grey;
uniform float Dim;
uniform float Blur;

// One tap of the blur, held inside the cropped source so an edge never pulls
// in the part of the picture the crop cut away.
vec4 tap(vec2 at, vec2 step, vec2 lo, vec2 hi) {
    return texture2D(Texture, clamp(at + step, lo, hi));
}

void main() {
    vec2 local = (uv - Crop.xy) / Crop.zw;
    vec2 p = local * Size - Size * 0.5;
    // The radius of the corner this quadrant reaches: Radii runs top-left,
    // top-right, bottom-right, bottom-left, and y grows downwards.
    float radius = p.x < 0.0
        ? (p.y < 0.0 ? Radii.x : Radii.w)
        : (p.y < 0.0 ? Radii.y : Radii.z);
    vec2 q = abs(p) - (Size * 0.5 - vec2(radius));
    float d = length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - radius;
    float a = clamp(0.5 - d, 0.0, 1.0);
    vec4 tex = texture2D(Texture, uv);
    if (Blur > 0.0) {
        // Two rings of eight taps around the centre, the inner one weighted
        // up: a soft disc, cheap enough for a grid of tiles.
        vec2 r = Blur / Size * Crop.zw;
        vec2 lo = Crop.xy;
        vec2 hi = Crop.xy + Crop.zw;
        vec2 h = r * 0.5;
        vec2 o = r * 0.7071;
        vec2 ho = h * 0.7071;
        vec4 inner = tap(uv, vec2(h.x, 0.0), lo, hi) + tap(uv, vec2(-h.x, 0.0), lo, hi)
            + tap(uv, vec2(0.0, h.y), lo, hi) + tap(uv, vec2(0.0, -h.y), lo, hi)
            + tap(uv, vec2(ho.x, ho.y), lo, hi) + tap(uv, vec2(-ho.x, ho.y), lo, hi)
            + tap(uv, vec2(ho.x, -ho.y), lo, hi) + tap(uv, vec2(-ho.x, -ho.y), lo, hi);
        vec4 outer = tap(uv, vec2(r.x, 0.0), lo, hi) + tap(uv, vec2(-r.x, 0.0), lo, hi)
            + tap(uv, vec2(0.0, r.y), lo, hi) + tap(uv, vec2(0.0, -r.y), lo, hi)
            + tap(uv, vec2(o.x, o.y), lo, hi) + tap(uv, vec2(-o.x, o.y), lo, hi)
            + tap(uv, vec2(o.x, -o.y), lo, hi) + tap(uv, vec2(-o.x, -o.y), lo, hi);
        tex = (tex * 2.0 + inner * 1.5 + outer) / 22.0;
    }
    float luma = dot(tex.rgb, vec3(0.299, 0.587, 0.114));
    vec3 rgb = mix(tex.rgb, vec3(luma), Grey);
    // The tint comes after the grey, so a tinted finish is a wash over the
    // picture rather than a colour the desaturation would then remove.
    vec4 c = vec4(rgb, tex.a) * color;
    c.rgb *= Dim;
    gl_FragColor = vec4(c.rgb, c.a * a);
}"#;

/// How a picture is finished as it is drawn, beyond its tint.
///
/// The site draws a listed Perp with [`Finish::GREY`]: its art loses its
/// colour while its caption and badge stay legible, so a wall of listed assets
/// reads inactive rather than only saying so. [`Finish::NONE`] is the default
/// and leaves the picture alone.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Finish {
    /// 0 = the picture's own colour, 1 = its luminance alone.
    pub grey: f32,
    /// Brightness multiplier: 1 = unchanged, 0.85 = a shade darker.
    pub dim: f32,
    /// How soft the picture is, as a radius in the frame's own units: 0 =
    /// sharp, 3 = its detail gone but its shapes still read.
    pub blur: f32,
}

impl Finish {
    /// The picture as it is: no desaturation, no dimming.
    pub const NONE: Self = Self {
        grey: 0.0,
        dim: 1.0,
        blur: 0.0,
    };
    /// Luminance only, at its own brightness.
    pub const GREY: Self = Self {
        grey: 1.0,
        dim: 1.0,
        blur: 0.0,
    };
}

impl Default for Finish {
    fn default() -> Self {
        Self::NONE
    }
}

/// Which way a texture's rows run: an image's top-down, a render target's bottom-up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Rows {
    TopDown,
    BottomUp,
}

/// Host-owned: create once the window exists, keep, draw through.
pub struct RoundedArt {
    material: Option<Material>,
}

impl RoundedArt {
    pub fn new() -> Self {
        let material = load_material(
            ShaderSource::Glsl {
                vertex: VERTEX,
                fragment: FRAGMENT,
            },
            MaterialParams {
                uniforms: vec![
                    UniformDesc::new("Size", UniformType::Float2),
                    UniformDesc::new("Radii", UniformType::Float4),
                    UniformDesc::new("Crop", UniformType::Float4),
                    UniformDesc::new("Grey", UniformType::Float1),
                    UniformDesc::new("Dim", UniformType::Float1),
                    UniformDesc::new("Blur", UniformType::Float1),
                ],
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
        let material = match material {
            Ok(m) => Some(m),
            Err(e) => {
                eprintln!(
                    "macroquad-gamekit: rounded art shader unavailable ({e:?}); corners will be square"
                );
                None
            }
        };
        Self { material }
    }

    /// Whether corners are actually rounded on this backend.
    pub fn rounds(&self) -> bool {
        self.material.is_some()
    }

    /// Draw `texture` filling `dest`, cropped to its shape and clipped to
    /// rounded corners: one radius, or [`Corners`] for each its own.
    pub fn draw(&self, texture: &Texture2D, dest: Rect, radius: impl Into<Corners>, tint: Color) {
        self.draw_with(texture, dest, radius, tint, Finish::NONE);
    }

    /// The same, finished: desaturated by `finish.grey`, dimmed by
    /// `finish.dim`, softened by `finish.blur`. On a backend where the shader
    /// cannot load, the picture is dimmed but cannot be desaturated or
    /// softened, and corners are square.
    pub fn draw_with(
        &self,
        texture: &Texture2D,
        dest: Rect,
        radius: impl Into<Corners>,
        tint: Color,
        finish: Finish,
    ) {
        self.draw_rows(texture, Rows::TopDown, dest, radius.into(), tint, finish);
    }

    /// The same, for a render target's texture, whose rows come out bottom-first: a frame
    /// drawn offscreen (a game inside a reel's phone) shown the right way up.
    pub fn draw_target(
        &self,
        texture: &Texture2D,
        dest: Rect,
        radius: impl Into<Corners>,
        tint: Color,
        finish: Finish,
    ) {
        self.draw_rows(texture, Rows::BottomUp, dest, radius.into(), tint, finish);
    }

    fn draw_rows(
        &self,
        texture: &Texture2D,
        rows: Rows,
        dest: Rect,
        corners: Corners,
        tint: Color,
        finish: Finish,
    ) {
        let tex = vec2(texture.width(), texture.height());
        let src = cover_source(tex, dest.size());
        let params = DrawTextureParams {
            dest_size: Some(dest.size()),
            source: Some(src),
            flip_y: rows == Rows::BottomUp,
            ..Default::default()
        };
        let Some(m) = &self.material else {
            let dimmed = Color::new(
                tint.r * finish.dim,
                tint.g * finish.dim,
                tint.b * finish.dim,
                tint.a,
            );
            draw_texture_ex(texture, dest.x, dest.y, dimmed, params);
            return;
        };
        m.set_uniform("Size", dest.size());
        // The shader reads the corners from the texture's coordinates, which
        // run bottom-up for a render target: its top is the frame's bottom.
        let corners = match rows {
            Rows::TopDown => corners,
            Rows::BottomUp => corners.flipped(),
        };
        m.set_uniform("Radii", corners.clamped(dest.size()).to_vec4());
        m.set_uniform(
            "Crop",
            vec4(src.x / tex.x, src.y / tex.y, src.w / tex.x, src.h / tex.y),
        );
        m.set_uniform("Grey", finish.grey.clamp(0.0, 1.0));
        m.set_uniform("Dim", finish.dim.max(0.0));
        m.set_uniform("Blur", finish.blur.max(0.0));
        gl_use_material(m);
        draw_texture_ex(texture, dest.x, dest.y, tint, params);
        gl_use_default_material();
    }
}

impl Default for RoundedArt {
    fn default() -> Self {
        Self::new()
    }
}
