//! A `kit-parts` model drawn live as a Blender cel plate is drawn.
//!
//! Four passes:
//!
//! 1. **Shadow**: depth from the sun into a map, packed into RGBA8 so WebGL1
//!    reads it back without an extension.
//! 2. **Tone**: each pixel's surface number, its tone step (Blender's cel
//!    brightness for a white diffuse surface, with the sun's shadow), and its
//!    depth.
//! 3. **Line**: the ink, as geometry. Each part's edges that can carry a line
//!    (`kit_parts::edges`, found as Freestyle finds them) are strips a fixed
//!    number of pixels wide; a silhouette edge shows only where its faces turn
//!    opposite ways to the view, and a line only where the tone pass saw its
//!    middle.
//! 4. **Composite** (a macroquad material): each surface's tone from the
//!    palette ([`Model::swatches`]), the [`Grade`], glow on group faces, and
//!    the ink.
//!
//! The first three go straight to miniquad, instanced: each part is one vertex
//! buffer, one index buffer and one buffer of where it stands, all uploaded
//! once. A pass is one draw call per part however many times it is placed, so
//! a bigger scene of the same parts costs the same calls. Nothing is drawn
//! again until the view, the sun, the grade or a moving placement changes.
//!
//! The shadow map is fitted to what is on screen, so zooming in spends its
//! texels on less; it is drawn again when the sun, the view or a moving
//! placement does. It is read with the four nearest texels blended, then
//! stepped, so a shadow's edge is hard but follows a line rather than the
//! texels' stairs.
//!
//! A [`Decal`] is a picture laid on a part's surface: a point, a frame and a
//! size in the part's own space, so it rides the part wherever it is placed.
//! [`Cel::mark`] takes them; a pass after the tones draws those parts again,
//! keeping only what falls inside each frame, and the composite lays the
//! picture over the tone, stepped by the tone it lies on ([`Marking`]), under
//! the ink.
//!
//! What the caller decides, as data: what each label is filled with
//! ([`Fill`]), the palette, the camera ([`View`]), the light ([`Light`]), and
//! per picture the sun's direction and the [`Grade`]. Nothing here names a
//! scene.

use std::collections::{BTreeSet, HashMap};

use anyhow::{anyhow, bail, Result};
use kit_mesh::{Label, Mesh};
use kit_parts::{corners, edges, Affine, Edge, Line, Placement, Show, Surface};
use macroquad::miniquad::{
    Bindings, BlendFactor, BlendState, BlendValue, BufferId, BufferLayout, BufferSource,
    BufferType, BufferUsage, Comparison, Equation, FilterMode as GlFilter, PassAction, Pipeline,
    PipelineParams, RenderPass, ShaderMeta, ShaderSource, TextureFormat, TextureId, TextureParams,
    UniformBlockLayout, UniformDesc, UniformType, UniformsSource, VertexAttribute, VertexFormat,
    VertexStep,
};
use macroquad::prelude::*;

const SCENE_VERTEX: &str = include_str!("shaders/scene.vert");
const SHADOW: &str = include_str!("shaders/shadow.frag");
const TONE: &str = include_str!("shaders/tone.frag");
const GLASS: &str = include_str!("shaders/glass.frag");
const MARK: &str = include_str!("shaders/mark.frag");
const LINE_VERTEX: &str = include_str!("shaders/line.vert");
const LINE: &str = include_str!("shaders/line.frag");
const COMPOSITE: &str = include_str!("shaders/composite.frag");

const QUAD_VERTEX: &str = r#"#version 100
attribute vec3 position;
attribute vec2 texcoord;
varying vec2 uv;
uniform mat4 Model;
uniform mat4 Projection;
void main() {
    gl_Position = Projection * Model * vec4(position, 1);
    uv = texcoord;
}"#;

/// The palette texture's width: one column per surface number.
pub const SWATCH_COLUMNS: u32 = 256;
/// Its height: the tones in [`Tone`] order, then a row whose red is how
/// brightly that surface glows with [`Grade::glow`] (0 for one that does not;
/// [`Cel::glow`] changes it), whose green is 255 where it takes [`Grime`],
/// and whose blue is how far it is drawn in its own light: its palette tone,
/// which the [`Grade`] and the lamps leave alone.
pub const SWATCH_ROWS: u32 = 5;

/// The tones a surface is painted in, darkest first; each is a palette row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    /// Out of the sun, turned away from the sky.
    Shadow = 0,
    /// Out of the sun, but turned up to the sky ([`Light::sky_facing`]): the
    /// reflected light a cel artist puts in a shadow to keep its form.
    SkyLit = 1,
    Mid = 2,
    Light = 3,
}

impl Tone {
    /// Every tone, in palette-row order.
    pub const ALL: [Tone; 4] = [Tone::Shadow, Tone::SkyLit, Tone::Mid, Tone::Light];
}

/// What a label is drawn as. Surface numbers are palette columns, from 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fill {
    /// One surface.
    Surface(u8),
    /// The first surface with the second in patches over it, split by a noise
    /// field over the ground plane ([`Patches`]).
    Patched([u8; 2]),
    /// The surface its placement's group member is ([`Model::member`]): one
    /// part, a different surface wherever it stands.
    Member,
    /// A pane ([`Glass`]): what is behind it shows, washed toward the glass's
    /// colour. It is inked, casts no shadow and takes none.
    Glass,
    /// Not drawn, and no neighbour for an ink edge.
    Hidden,
}

/// How [`Fill::Glass`] is drawn, sRGB.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Glass {
    /// What shows through a pane goes `share` of the way toward `colour`,
    /// before the grade.
    pub colour: [f32; 3],
    pub share: f32,
    /// Where a pane faces halfway between the sun and the camera to within
    /// `glint_deg`, it goes `glint_share` further toward `glint`, by the
    /// [`Grade::light`] of the hour: a hard-edged highlight.
    pub glint: [f32; 3],
    pub glint_share: f32,
    pub glint_deg: f32,
}

/// Dirt on the surfaces the palette marks: hard-edged shapes in one colour,
/// as cel art draws wear. A grimed pixel keeps its tone and goes `share` of
/// the way toward `colour`, before the grade. Lengths are in the model's
/// units; z is up.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Grime {
    /// sRGB.
    pub colour: [f32; 3],
    /// 0 for none.
    pub share: f32,
    /// Everything below this height is splashed.
    pub splash: f32,
    /// How far the splash's edge wanders up and down.
    pub ragged: f32,
    /// The share of a wall that runs with streaks, 0 to 1.
    pub streaks: f32,
    /// How steep a face must be to streak: its normal's height, at most.
    pub steep: f32,
    /// The frequency of the splash's edge, per unit; streaks are finer.
    pub grain: f32,
}

impl Grime {
    pub const NONE: Grime = Grime {
        colour: [0.0; 3],
        share: 0.0,
        splash: 0.0,
        ragged: 0.0,
        streaks: 0.0,
        steep: 0.0,
        grain: 1.0,
    };
}

/// The patch field a [`Fill::Patched`] surface is split by.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Patches {
    /// Where the second surface starts, in the field's 0..1.
    pub split: f32,
    /// The field's frequency, per metre.
    pub scale: f32,
}

/// The fixed orthographic camera the scene is drawn from, as Blender's.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    /// From the scene toward the camera.
    pub toward: [f32; 3],
    /// The point at the middle of the full canvas.
    pub target: [f32; 3],
    /// Half the full canvas's height, metres.
    pub half_height: f32,
    /// The full canvas, pixels: what a picture's region is given in.
    pub canvas: [u32; 2],
    pub stand: Stand,
}

/// Where the camera stands along its line of sight. It sees square-on from
/// anywhere, so this decides only what is in front of it and drawn.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Stand {
    /// So far back that all the scene is in front of it: a map's.
    Afar,
    /// This far from the target, metres, and nothing nearer it is drawn: a
    /// film's, whose camera stands inside its set.
    At(f32),
}

/// How bright a white diffuse surface is: the sun's strength times how
/// squarely it faces the sun, if the sun reaches it, plus the sky. Below
/// `steps[0]` is shadow, below `steps[1]` mid, and light above. A shadowed
/// face whose normal points further up than `sky_facing` (its height, -1 to
/// 1) takes [`Tone::SkyLit`] rather than [`Tone::Shadow`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Light {
    pub sun: f32,
    pub sky: f32,
    pub steps: [f32; 2],
    pub sky_facing: f32,
    /// How bright a white surface the [`Lamp`]s light must be to take far
    /// lamplight, and near: stepped like the sun, on lamplight alone.
    pub lamp_steps: [f32; 2],
}

/// The most lamps a model may have: the tone pass walks every one of them for
/// every pixel.
pub const MAX_LAMPS: usize = 16;

/// Light worked out for each pixel: a white surface facing a lamp squarely
/// `d` away is `power / d²` bright, less as it turns away, and less again as
/// it leaves the lamp's [`Throw`]. Lamps cast no shadows.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Lamp {
    /// The middle of the lamp.
    pub at: [f32; 3],
    pub power: f32,
    pub throw: Throw,
}

/// Which way a [`Lamp`] throws its light.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Throw {
    /// Every way from a point: a bare bulb.
    Round,
    /// Out of an opening, as a Blender area light the opening's size: a
    /// panel `size` across (level, then upright or tipped with it),
    /// elliptical if `round`, facing `out`, which may tip up or down but not
    /// point straight up or down.
    ///
    /// Its light falls off as the cosine off `out`, and as a disc of the
    /// panel's area does with distance, so it stays finite close to. Its
    /// `spread_deg` fan is measured from the panel's nearest point, so the
    /// ground at the foot of a door is inside it, as in Blender; outside, the
    /// light fades to nothing as the angle's tangent reaches that of half
    /// the spread.
    Out {
        out: [f32; 3],
        size: [f32; 2],
        round: bool,
        spread_deg: f32,
    },
}

/// The colour grade over the tones at one moment, sRGB.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Grade {
    /// How strongly the sun (or the moon in its place) lights the scene, as
    /// a share of [`Light::sun`]. Lower, fewer faces reach the lighter tone
    /// steps and its shadows read softer; the sky's light is left as it is.
    pub light: f32,
    /// Every tone times this, then washed toward `toward` by `wash`.
    pub tint: [f32; 3],
    pub wash: f32,
    pub toward: [f32; 3],
    /// How far glowing surfaces go toward `glow`, and how far up the lamps
    /// are.
    pub lamps: f32,
    /// How far far lamplight pulls a surface toward `glow`, and near, at full
    /// `lamps`.
    pub lamplight: [f32; 2],
    pub glow: [f32; 3],
    /// The ink, and what shows where there is no surface.
    pub ink: [f32; 3],
}

/// Figures the passes are drawn to that a Blender render has no counterpart
/// for. Lengths in the scene's units (metres).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Draw {
    /// The sun's shadow map, texels a side.
    pub shadow_texels: u32,
    /// How far past the model the shadow map reaches.
    pub shadow_margin: f32,
    /// How far a point is pushed along its normal before it looks itself up
    /// in the shadow map; and the depth it must clear after that.
    pub shadow_offset: f32,
    pub shadow_bias: f32,
    /// The camera's depth range, either side of the frame.
    pub depth_range: f32,
    /// How far behind the surface the tone pass saw a line's middle may be
    /// and still show: the tone pass's depth is 16-bit, and a pixel's middle
    /// is up to half a pixel off the edge.
    pub line_tolerance: f32,
    /// Drawn at this many times the pixels it is shown at, then shrunk: a
    /// Blender plate's edges are antialiased, and the passes cannot be.
    pub supersample: u32,
    /// The largest target side drawn into: phone GPUs commonly give 4096. A
    /// picture that would exceed it supersampled is drawn at its own size.
    pub max_target: u32,
}

impl Draw {
    /// For a scene in metres a few tens across.
    pub const METRES: Draw = Draw {
        shadow_texels: 4096,
        shadow_margin: 4.0,
        shadow_offset: 0.04,
        shadow_bias: 0.0005,
        depth_range: 400.0,
        // 0.15 let a post's top rim, 6 cm under the panel it holds, show
        // through the panel.
        line_tolerance: 0.04,
        supersample: 2,
        max_target: 4096,
    };

    /// For one subject a few metres tall, seen close on a set: a tenth the
    /// depth, so the tone pass's 16 bits tell a rib from the groove beside
    /// it, and a line a centimetre under a surface stays hidden.
    pub const CLOSE: Draw = Draw {
        shadow_offset: 0.01,
        depth_range: 40.0,
        // 0.004 broke silhouettes into dashes; 0.04 let a boot's ribs show
        // through it as a fringe.
        line_tolerance: 0.012,
        ..Draw::METRES
    };
}

/// A scene to draw: its parts, where they stand, and what everything is.
pub struct Model<'a> {
    pub parts: &'a [Mesh],
    pub placements: &'a [Placement],
    /// The placements that may move after upload, by index: only these can
    /// be given to [`Cel::place`]. Their parts' instances are kept on the CPU
    /// too and sent again when one moves; every other part's go up once.
    pub moving: &'a [usize],
    /// What each label is drawn as.
    pub fill: &'a dyn Fn(Label) -> Fill,
    /// The surface a [`Fill::Member`] face is, for each group member a
    /// placement can carry.
    pub member: &'a dyn Fn(usize) -> Option<u8>,
    /// Labels that run out of the frame (the ground), left out of the extent
    /// the sun's shadow map covers.
    pub scenery: &'a [Label],
    pub surface: Surface,
    pub line: Line,
    pub patches: Patches,
    /// The palette: RGBA8, [`SWATCH_COLUMNS`] × [`SWATCH_ROWS`].
    pub swatches: &'a [u8],
    pub view: View,
    pub light: Light,
    /// At most [`MAX_LAMPS`].
    pub lamps: &'a [Lamp],
    pub glass: Glass,
    pub grime: Grime,
    pub draw: Draw,
}

#[repr(C)]
struct LineUniforms {
    view: Mat4,
    toward: Vec4,
    line: Vec4,
}

/// One corner of an edge's strip, in its part's frame.
#[repr(C)]
#[derive(Clone, Copy)]
struct LineVertex {
    a: [f32; 3],
    b: [f32; 3],
    faces: [[f32; 3]; 2],
    /// Which end, which side, and whether only as a silhouette.
    corner: [f32; 3],
}

#[repr(C)]
struct SceneUniforms {
    view: Mat4,
    light: Mat4,
    toward: Vec4,
    sun: Vec4,
    shade: Vec4,
    ground: Vec4,
    map: Vec4,
    /// Three for each lamp: where it is and its power (0: no lamp); the way
    /// it throws and the tangent of half its spread (0: round); the panel's
    /// half width and half height, its area over π, and 1 when elliptical.
    lamps: [Vec4; LAMP_VECTORS * MAX_LAMPS],
    /// For the glass pass: one texel of the tone pass, the cosine a pane
    /// glints within, and how far behind a surface it may be and show.
    pane: Vec4,
    /// The splash's height and how far its edge wanders; the share of a wall
    /// that streaks; the field's frequency.
    grime: Vec4,
    /// x: how steep a face must be to streak.
    wear: Vec4,
    /// For the mark pass, the decal being drawn ([`Decal`]): its middle and
    /// its depth; its right and one over its width; its up and one over its
    /// height; the way it faces and how squarely a face must face it.
    mark_at: Vec4,
    mark_right: Vec4,
    mark_up: Vec4,
    mark_out: Vec4,
}

/// A picture painted onto a part: straight through a frame on it, in the
/// part's own frame as built, so it goes wherever the part is placed. Every
/// placement of the part wears it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Decal<'a> {
    /// The parts it is painted on, as [`Model::parts`] numbers them.
    pub parts: &'a [usize],
    /// The frame's middle, the way it faces, and which ways the picture's
    /// right and top are: unit, and square to one another.
    pub at: [f32; 3],
    pub normal: [f32; 3],
    pub right: [f32; 3],
    pub up: [f32; 3],
    /// How wide and tall the picture is painted.
    pub size: [f32; 2],
    /// How far either side of the frame, along its normal, it is painted:
    /// more than the surface curves away under it.
    pub depth: f32,
    /// The picture: RGBA8, its top row first, `pixels` wide and tall.
    pub picture: &'a [u8],
    pub pixels: [u32; 2],
}

/// How decals are drawn.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Marking {
    /// How bright a decal's paint is on a surface in each tone, in
    /// [`Tone`]'s order: what steps it with the light it is in.
    pub tones: [f32; 4],
    /// How squarely a face must face a decal's frame to take it (a cosine):
    /// keeps it off the far side of what it is painted through.
    pub facing: f32,
}

impl Marking {
    /// Chosen by eye on a walker's pod.
    pub const CEL: Marking = Marking {
        tones: [0.5, 0.66, 0.84, 1.0],
        facing: 0.2,
    };
}

/// A decal on the GPU.
struct Mark {
    /// The batches of the parts it is painted on.
    batches: Vec<usize>,
    at: Vec4,
    right: Vec4,
    up: Vec4,
    out: Vec3,
    picture: Texture2D,
}

/// The vectors each lamp takes in the scene uniforms.
const LAMP_VECTORS: usize = 3;

fn scene_uniforms() -> UniformBlockLayout {
    UniformBlockLayout {
        uniforms: vec![
            UniformDesc::new("view", UniformType::Mat4),
            UniformDesc::new("light", UniformType::Mat4),
            UniformDesc::new("toward", UniformType::Float4),
            UniformDesc::new("sun", UniformType::Float4),
            UniformDesc::new("shade", UniformType::Float4),
            UniformDesc::new("ground", UniformType::Float4),
            UniformDesc::new("map", UniformType::Float4),
            UniformDesc::new("lamps", UniformType::Float4).array(LAMP_VECTORS * MAX_LAMPS),
            UniformDesc::new("pane", UniformType::Float4),
            UniformDesc::new("grime", UniformType::Float4),
            UniformDesc::new("wear", UniformType::Float4),
            UniformDesc::new("mark_at", UniformType::Float4),
            UniformDesc::new("mark_right", UniformType::Float4),
            UniformDesc::new("mark_up", UniformType::Float4),
            UniformDesc::new("mark_out", UniformType::Float4),
        ],
    }
}

/// The lamps as the tone pass reads them.
fn lamp_uniforms(lamps: &[Lamp]) -> [Vec4; LAMP_VECTORS * MAX_LAMPS] {
    let mut packed = [Vec4::ZERO; LAMP_VECTORS * MAX_LAMPS];
    for (k, lamp) in lamps.iter().enumerate() {
        let [at, aim, panel] = &mut packed[LAMP_VECTORS * k..LAMP_VECTORS * (k + 1)] else {
            unreachable!("LAMP_VECTORS is 3")
        };
        *at = v3(lamp.at).extend(lamp.power);
        if let Throw::Out {
            out,
            size: [w, h],
            round,
            spread_deg,
        } = lamp.throw
        {
            *aim = v3(out)
                .normalize()
                .extend((spread_deg.to_radians() / 2.0).tan());
            let (area, ellipse) = if round {
                (std::f32::consts::PI * w * h / 4.0, 1.0)
            } else {
                (w * h, 0.0)
            };
            *panel = vec4(w / 2.0, h / 2.0, area / std::f32::consts::PI, ellipse);
        }
    }
    packed
}

/// A corner of a part, in the part's own frame.
#[repr(C)]
#[derive(Clone, Copy)]
struct Vertex {
    position: [f32; 3],
    normal: [f32; 3],
    /// The surface number, or -1 on a member face; and the patches' surface
    /// number (0 when none).
    ids: [f32; 2],
}

impl Vertex {
    /// Corners the same in every way are one vertex.
    fn key(&self) -> [u32; 8] {
        let [a, b, c] = self.position.map(f32::to_bits);
        let [d, e, f] = self.normal.map(f32::to_bits);
        let [g, h] = self.ids.map(f32::to_bits);
        [a, b, c, d, e, f, g, h]
    }
}

/// One placement of a part: `kit_parts::Affine`'s columns, the columns that
/// carry a normal, and the surface its member faces are (0 when none).
#[repr(C)]
#[derive(Clone, Copy)]
struct Instance {
    axes: [[f32; 3]; 4],
    normals: [[f32; 3]; 3],
    member: f32,
}

/// Which of a part's geometry a pass draws.
#[derive(Clone, Copy)]
enum Of {
    Faces,
    Panes,
    Lines,
}

impl Batch {
    fn of(&self, of: Of) -> Option<&Drawn> {
        match of {
            Of::Faces => self.faces.as_ref(),
            Of::Panes => self.panes.as_ref(),
            Of::Lines => self.lines.as_ref(),
        }
    }
}

/// Something drawn from a vertex and an index buffer.
struct Drawn {
    vertices: BufferId,
    indices: BufferId,
    count: i32,
}

/// A part on the GPU, its lines, and every place it stands.
struct Batch {
    faces: Option<Drawn>,
    /// Its [`Fill::Glass`] faces.
    panes: Option<Drawn>,
    lines: Option<Drawn>,
    instances: BufferId,
    placed: i32,
    /// For a part with a moving placement: its instances as last placed, and
    /// whether they have changed since they were sent.
    moving: Option<(Vec<Instance>, Sent)>,
}

/// Whether the GPU holds a moving part's instances as last placed.
#[derive(Clone, Copy, PartialEq)]
enum Sent {
    Current,
    Stale,
}

fn upload<T>(vertices: &[T], indices: &[u32]) -> Result<Option<Drawn>> {
    if indices.is_empty() {
        return Ok(None);
    }
    let ctx = unsafe { get_internal_gl() }.quad_context;
    Ok(Some(Drawn {
        vertices: ctx.new_buffer(
            BufferType::VertexBuffer,
            BufferUsage::Immutable,
            BufferSource::slice(vertices),
        ),
        indices: index_buffer(indices)?,
        count: indices.len() as i32,
    }))
}

/// What the last picture showed: drawn again only when this changes.
#[derive(Clone, Copy, PartialEq)]
struct Shown {
    size: [u32; 2],
    centre: Vec2,
    half: Vec2,
    sun: Vec3,
    grade: Grade,
}

/// Upload `indices` as 16-bit. A macroquad web page runs WebGL1, where 32-bit
/// indices need `OES_element_index_uint`, which gl.js never asks for: a part
/// past 65,535 corners would draw nothing there, so it is refused everywhere.
fn index_buffer(indices: &[u32]) -> Result<BufferId> {
    let short = indices
        .iter()
        .map(|&i| u16::try_from(i))
        .collect::<Result<Vec<u16>, _>>()
        .map_err(|_| anyhow!("a part has more than 65,535 corners, more than WebGL1 can index"))?;
    let ctx = unsafe { get_internal_gl() }.quad_context;
    Ok(ctx.new_buffer(
        BufferType::IndexBuffer,
        BufferUsage::Immutable,
        BufferSource::slice(&short),
    ))
}

/// A colour and depth target to draw a pass into.
struct Target {
    colour: TextureId,
    pass: RenderPass,
    size: [u32; 2],
}

fn target(size: [u32; 2], filter: GlFilter) -> Target {
    let ctx = unsafe { get_internal_gl() }.quad_context;
    let params = |format| TextureParams {
        width: size[0],
        height: size[1],
        format,
        min_filter: filter,
        mag_filter: filter,
        ..Default::default()
    };
    let colour = ctx.new_render_texture(params(TextureFormat::RGBA8));
    let depth = ctx.new_render_texture(params(TextureFormat::Depth));
    let pass = ctx.new_render_pass(colour, Some(depth));
    Target { colour, pass, size }
}

impl Target {
    fn drop_now(self) {
        let ctx = unsafe { get_internal_gl() }.quad_context;
        ctx.delete_render_pass(self.pass);
    }
}

/// A pipeline drawing a part's `per_vertex` buffer once for each placement in
/// its instance buffer ([`Instance`]). Every instance attribute is listed
/// whether or not the shader reads it: they set where each one sits.
fn instanced(
    vertex: &str,
    fragment: &str,
    meta: ShaderMeta,
    per_vertex: &[VertexAttribute],
    params: PipelineParams,
) -> Result<Pipeline> {
    let ctx = unsafe { get_internal_gl() }.quad_context;
    let shader = ctx
        .new_shader(ShaderSource::Glsl { vertex, fragment }, meta)
        .map_err(|e| anyhow!("a cel shader: {e:?}"))?;
    let mut attributes = per_vertex.to_vec();
    attributes.extend(
        [
            ("in_mx", VertexFormat::Float3),
            ("in_my", VertexFormat::Float3),
            ("in_mz", VertexFormat::Float3),
            ("in_mt", VertexFormat::Float3),
            ("in_nx", VertexFormat::Float3),
            ("in_ny", VertexFormat::Float3),
            ("in_nz", VertexFormat::Float3),
            ("in_member", VertexFormat::Float1),
        ]
        .map(|(name, format)| VertexAttribute::with_buffer(name, format, 1)),
    );
    Ok(ctx.new_pipeline(
        &[
            BufferLayout::default(),
            BufferLayout {
                step_func: VertexStep::PerInstance,
                ..Default::default()
            },
        ],
        &attributes,
        shader,
        params,
    ))
}

/// A pipeline drawing faces with `fragment`, which reads the textures
/// `images`.
fn scene_pipeline(fragment: &str, images: &[&str]) -> Result<Pipeline> {
    instanced(
        SCENE_VERTEX,
        fragment,
        ShaderMeta {
            uniforms: scene_uniforms(),
            images: images.iter().map(|&image| image.to_owned()).collect(),
        },
        &[
            VertexAttribute::new("in_pos", VertexFormat::Float3),
            VertexAttribute::new("in_normal", VertexFormat::Float3),
            VertexAttribute::new("in_ids", VertexFormat::Float2),
        ],
        PipelineParams {
            depth_test: Comparison::LessOrEqual,
            depth_write: true,
            ..Default::default()
        },
    )
}

/// Lines add their cover over what is there, premultiplied, and test their
/// own depth against the tone pass rather than a depth buffer.
fn line_pipeline() -> Result<Pipeline> {
    instanced(
        LINE_VERTEX,
        LINE,
        ShaderMeta {
            uniforms: UniformBlockLayout {
                uniforms: vec![
                    UniformDesc::new("view", UniformType::Mat4),
                    UniformDesc::new("toward", UniformType::Float4),
                    UniformDesc::new("line", UniformType::Float4),
                ],
            },
            images: vec!["tone".to_owned()],
        },
        &[
            VertexAttribute::new("in_a", VertexFormat::Float3),
            VertexAttribute::new("in_b", VertexFormat::Float3),
            VertexAttribute::new("in_n1", VertexFormat::Float3),
            VertexAttribute::new("in_n2", VertexFormat::Float3),
            VertexAttribute::new("in_corner", VertexFormat::Float3),
        ],
        PipelineParams {
            depth_test: Comparison::Always,
            depth_write: false,
            color_blend: Some(BlendState::new(
                Equation::Add,
                BlendFactor::One,
                BlendFactor::OneMinusValue(BlendValue::SourceAlpha),
            )),
            ..Default::default()
        },
    )
}

/// A part's edges as strips: four corners and two triangles each.
fn strips(edges: Vec<Edge>) -> (Vec<LineVertex>, Vec<u32>) {
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    for edge in edges {
        let only = if edge.show == Show::Silhouette {
            1.0
        } else {
            0.0
        };
        let first = vertices.len() as u32;
        for (end, side) in [(0.0, -1.0), (0.0, 1.0), (1.0, 1.0), (1.0, -1.0)] {
            vertices.push(LineVertex {
                a: edge.a,
                b: edge.b,
                faces: edge.faces,
                corner: [end, side, only],
            });
        }
        indices.extend([0, 1, 2, 0, 2, 3].map(|k| first + k));
    }
    (vertices, indices)
}

fn v3(a: [f32; 3]) -> Vec3 {
    Vec3::from_array(a)
}

/// One scene on the GPU, ready to draw under any sun and grade from any
/// region of its view.
pub struct Cel {
    view: View,
    light: Light,
    lamps: [Vec4; LAMP_VECTORS * MAX_LAMPS],
    glass: Glass,
    grime: Grime,
    line: Line,
    draw: Draw,
    patches: Patches,
    palette: Texture2D,
    /// The palette's bytes as last sent.
    swatches: Vec<u8>,
    batches: Vec<Batch>,
    triangles: usize,
    lines: usize,
    shadow_pipe: Pipeline,
    tone_pipe: Pipeline,
    glass_pipe: Pipeline,
    mark_pipe: Pipeline,
    line_pipe: Pipeline,
    composite: Material,
    shadow: Target,
    tone: Option<Target>,
    ink: Option<Target>,
    /// The mark pass's picture: each decal's paint where it is seen.
    marked: Option<Target>,
    marks: Vec<Mark>,
    marking: Marking,
    /// Each drawn part's batch.
    part_batches: HashMap<usize, usize>,
    /// The model's extent, without its scenery.
    bounds: [Vec3; 2],
    /// The picture's size, and its supersampled and shown targets.
    pictures: Option<([u32; 2], RenderTarget, RenderTarget)>,
    /// The way the light travelled when the shadow map was last drawn, and
    /// the region of the model it was fitted to.
    shadow_drawn: Option<(Vec3, [Vec3; 2])>,
    /// What the shown target holds.
    shown: Option<Shown>,
    /// Each moving placement's batch, and its slot in that batch's instances.
    slots: HashMap<usize, (usize, usize)>,
}

impl Cel {
    /// Upload `model`: each part once, its corners smoothed as Blender
    /// smooths them and its ink edges as strips, and where it stands.
    pub fn new(model: &Model) -> Result<Self> {
        let size = (SWATCH_COLUMNS * SWATCH_ROWS * 4) as usize;
        if model.swatches.len() != size {
            bail!(
                "the palette is {} bytes, not {SWATCH_COLUMNS} × {SWATCH_ROWS} RGBA ({size})",
                model.swatches.len()
            );
        }
        let palette =
            Texture2D::from_rgba8(SWATCH_COLUMNS as u16, SWATCH_ROWS as u16, model.swatches);
        palette.set_filter(FilterMode::Nearest);
        if model.lamps.len() > MAX_LAMPS {
            bail!(
                "{} lamps; the tone pass walks at most {MAX_LAMPS}",
                model.lamps.len()
            );
        }

        let ctx = unsafe { get_internal_gl() }.quad_context;
        if !ctx.info().features.instancing {
            bail!("this GPU cannot draw instances, which the cel renderer is built on");
        }

        // Hidden labels are left out of both the faces and the edges.
        let labels: BTreeSet<Label> = model
            .parts
            .iter()
            .flat_map(|p| p.labels.iter().copied())
            .collect();
        let hidden: Vec<Label> = labels
            .into_iter()
            .filter(|l| (model.fill)(l) == Fill::Hidden)
            .collect();

        // Where each part stands, and the extent without the scenery.
        let mut placed: Vec<Vec<Instance>> = vec![Vec::new(); model.parts.len()];
        // A moving placement's part, and its slot among that part's.
        let mut moving_slots: HashMap<usize, (usize, usize)> = HashMap::new();
        for &index in model.moving {
            if index >= model.placements.len() {
                bail!("moving placement {index} is not one of the model's");
            }
        }
        let mut low = Vec3::splat(f32::MAX);
        let mut high = Vec3::splat(f32::MIN);
        for (index, placement) in model.placements.iter().enumerate() {
            if model.moving.contains(&index) {
                moving_slots.insert(index, (placement.part, placed[placement.part].len()));
            }
            let member = match placement.member {
                None => 0.0,
                Some(m) => match (model.member)(m) {
                    Some(id) => f32::from(id),
                    None => bail!("group member {m} has no surface"),
                },
            };
            let at = placement.at;
            let part = &model.parts[placement.part];
            if part.labels.iter().any(|l| !model.scenery.contains(l)) {
                for p in &part.positions {
                    let p = v3(at.apply(*p));
                    low = low.min(p);
                    high = high.max(p);
                }
            }
            placed[placement.part].push(Instance {
                axes: [at.x, at.y, at.z, at.t],
                normals: at.normals(),
                member,
            });
        }

        // Each part once, corners alike in every way merged into one vertex.
        let mut batches = Vec::new();
        let (mut triangles, mut lines) = (0, 0);
        let mut slots = HashMap::new();
        let mut part_batches: HashMap<usize, usize> = HashMap::new();
        for (index, (part, instances)) in model.parts.iter().zip(placed).enumerate() {
            if instances.is_empty() {
                continue;
            }
            let mut vertices: Vec<Vertex> = Vec::new();
            let mut indices: Vec<u32> = Vec::new();
            let mut merged: HashMap<[u32; 8], u32> = HashMap::new();
            // Panes are kept apart: they are drawn in their own pass.
            let mut pane_vertices: Vec<Vertex> = Vec::new();
            let mut pane_indices: Vec<u32> = Vec::new();
            for (corners, label) in corners(part, &model.surface, &hidden) {
                let ids = match (model.fill)(label) {
                    Fill::Surface(id) => [f32::from(id), 0.0],
                    Fill::Patched([a, b]) => [f32::from(a), f32::from(b)],
                    Fill::Member => [-1.0, 0.0],
                    Fill::Glass => {
                        for corner in corners {
                            pane_indices.push(pane_vertices.len() as u32);
                            pane_vertices.push(Vertex {
                                position: corner.position,
                                normal: corner.normal,
                                ids: [0.0; 2],
                            });
                        }
                        continue;
                    }
                    Fill::Hidden => continue,
                };
                for corner in corners {
                    let vertex = Vertex {
                        position: corner.position,
                        normal: corner.normal,
                        ids,
                    };
                    let index = *merged.entry(vertex.key()).or_insert_with(|| {
                        vertices.push(vertex);
                        vertices.len() as u32 - 1
                    });
                    indices.push(index);
                }
            }
            let (line_vertices, line_indices) =
                strips(edges(part, &model.surface, &model.line, &hidden));
            if indices.is_empty() && pane_indices.is_empty() && line_indices.is_empty() {
                continue;
            }
            triangles += (indices.len() + pane_indices.len()) / 3 * instances.len();
            lines += line_indices.len() / 6 * instances.len();
            let batch = batches.len();
            part_batches.insert(index, batch);
            let mut moves = false;
            for (&placement, &(part, slot)) in &moving_slots {
                if part == index {
                    slots.insert(placement, (batch, slot));
                    moves = true;
                }
            }
            let usage = if moves {
                BufferUsage::Dynamic
            } else {
                BufferUsage::Immutable
            };
            batches.push(Batch {
                faces: upload(&vertices, &indices)?,
                panes: upload(&pane_vertices, &pane_indices)?,
                lines: upload(&line_vertices, &line_indices)?,
                instances: ctx.new_buffer(
                    BufferType::VertexBuffer,
                    usage,
                    BufferSource::slice(&instances),
                ),
                placed: instances.len() as i32,
                moving: moves.then_some((instances, Sent::Current)),
            });
        }

        let composite = load_material(
            ShaderSource::Glsl {
                vertex: QUAD_VERTEX,
                fragment: COMPOSITE,
            },
            MaterialParams {
                uniforms: [
                    "texel",
                    "tint_wash",
                    "toward_lamps",
                    "glow",
                    "lamplight",
                    "glass",
                    "glint",
                    "grime",
                    "ink_colour",
                    "mark_tones",
                ]
                .iter()
                .map(|name| UniformDesc::new(name, UniformType::Float4))
                .collect(),
                textures: vec!["ink".to_owned(), "palette".to_owned(), "marks".to_owned()],
                ..Default::default()
            },
        )
        .map_err(|e| anyhow!("the composite shader: {e:?}"))?;

        let side = model.draw.shadow_texels;
        Ok(Self {
            view: model.view,
            light: model.light,
            lamps: lamp_uniforms(model.lamps),
            glass: model.glass,
            grime: model.grime,
            line: model.line,
            draw: model.draw,
            patches: model.patches,
            palette,
            swatches: model.swatches.to_vec(),
            batches,
            triangles,
            lines,
            shadow_pipe: scene_pipeline(SHADOW, &["shadow"])?,
            tone_pipe: scene_pipeline(TONE, &["shadow"])?,
            glass_pipe: scene_pipeline(GLASS, &["tone"])?,
            mark_pipe: scene_pipeline(MARK, &["tone", "picture"])?,
            line_pipe: line_pipeline()?,
            composite,
            shadow: target([side, side], GlFilter::Nearest),
            tone: None,
            ink: None,
            marked: None,
            marks: Vec::new(),
            marking: Marking::CEL,
            part_batches,
            bounds: [low, high],
            pictures: None,
            shadow_drawn: None,
            shown: None,
            slots,
        })
    }

    /// Move a placement named in [`Model::moving`] to stand at `at`. It is
    /// sent to the GPU with the next picture, which is then drawn again.
    pub fn place(&mut self, placement: usize, at: Affine) -> Result<()> {
        let Some(&(batch, slot)) = self.slots.get(&placement) else {
            bail!("placement {placement} was not named as moving, or draws nothing");
        };
        let Some((instances, sent)) = self.batches[batch].moving.as_mut() else {
            bail!("placement {placement}'s part was uploaded as still");
        };
        let instance = &mut instances[slot];
        let axes = [at.x, at.y, at.z, at.t];
        if instance.axes != axes {
            instance.axes = axes;
            instance.normals = at.normals();
            *sent = Sent::Stale;
        }
        Ok(())
    }

    /// Move the camera: a film's, which turns about its subject and cuts,
    /// where a map's only pans and zooms. The next picture is drawn again
    /// if it differs from the last.
    pub fn look(&mut self, view: View) {
        if self.view != view {
            self.view = view;
            self.shown = None;
            self.shadow_drawn = None;
        }
    }

    /// Change the lamps: at most [`MAX_LAMPS`]. The next picture is drawn
    /// again if they differ from the last.
    pub fn light(&mut self, lamps: &[Lamp]) -> Result<()> {
        if lamps.len() > MAX_LAMPS {
            bail!(
                "{} lamps; the tone pass walks at most {MAX_LAMPS}",
                lamps.len()
            );
        }
        let packed = lamp_uniforms(lamps);
        if packed != self.lamps {
            self.lamps = packed;
            self.shown = None;
        }
        Ok(())
    }

    /// Change how brightly surfaces glow: each surface number with its
    /// level, 0 to 1. A surface not named keeps its level. The next picture
    /// is drawn again if any differs from the last.
    pub fn glow(&mut self, levels: &[(u8, f32)]) {
        let row = (SWATCH_ROWS - 1) * SWATCH_COLUMNS;
        let mut changed = false;
        for &(surface, level) in levels {
            let at = ((row + u32::from(surface)) * 4) as usize;
            let byte = (level.clamp(0.0, 1.0) * 255.0).round() as u8;
            if self.swatches[at] != byte {
                self.swatches[at] = byte;
                changed = true;
            }
        }
        if changed {
            self.palette
                .update_from_bytes(SWATCH_COLUMNS, SWATCH_ROWS, &self.swatches);
            self.shown = None;
        }
    }

    /// Send every moved part's instances; true when any had moved.
    fn send_moved(&mut self) -> bool {
        let ctx = unsafe { get_internal_gl() }.quad_context;
        let mut any = false;
        for batch in &mut self.batches {
            if let Some((instances, sent @ Sent::Stale)) = batch.moving.as_mut() {
                ctx.buffer_update(batch.instances, BufferSource::slice(instances));
                *sent = Sent::Current;
                any = true;
            }
        }
        any
    }

    /// Triangles drawn in a pass, every placement counted.
    pub fn triangles(&self) -> usize {
        self.triangles
    }

    /// Edges that may carry ink, every placement counted.
    pub fn lines(&self) -> usize {
        self.lines
    }

    /// Draw calls a pass takes: one a part.
    pub fn calls(&self) -> usize {
        self.batches.len()
    }

    /// The model's extent with the shadow margin round it.
    fn reach(&self) -> [Vec3; 2] {
        let [low, high] = self.bounds;
        let margin = Vec3::splat(self.draw.shadow_margin);
        [low - margin, high + margin]
    }

    /// The part of the model's extent the camera sees showing canvas region
    /// `centre ± half`: where shadows can land on screen.
    fn seen(&self, centre: Vec2, half: Vec2) -> [Vec3; 2] {
        let [low, high] = self.reach();
        let unview = self.camera(centre, half).inverse();
        let mut lo = Vec2::splat(f32::MAX);
        let mut hi = Vec2::splat(f32::MIN);
        // Each corner of the screen is a ray through the scene; where it
        // crosses the extent's floor and ceiling bounds what is seen.
        for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
            let near = unview.project_point3(vec3(x, y, -1.0));
            let far = unview.project_point3(vec3(x, y, 1.0));
            for z in [low.z, high.z] {
                let t = (z - near.z) / (far.z - near.z);
                let p = near.lerp(far, t).truncate();
                lo = lo.min(p);
                hi = hi.max(p);
            }
        }
        let lo = lo.max(low.truncate());
        let hi = hi.min(high.truncate());
        if lo.x >= hi.x || lo.y >= hi.y {
            // Nothing of the model on screen: any shadow map will do.
            return [low, high];
        }
        [lo.extend(low.z), hi.extend(high.z)]
    }

    /// The sun's view, looking the way the light travels: an orthographic box
    /// as deep as the whole model, so every caster is in it, and as wide as
    /// `seen`, so its texels are spent where shadows land on screen. A
    /// caster off screen still shadows what is on it: in the sun's view both
    /// stand at the same point.
    fn light_view(&self, travels: Vec3, seen: [Vec3; 2]) -> Mat4 {
        let [low, high] = self.reach();
        let centre = (low + high) / 2.0;
        let up = if travels.z.abs() > 0.95 {
            Vec3::Y
        } else {
            Vec3::Z
        };
        let reach = (high - low).length();
        let look = Mat4::look_at_rh(centre - travels * reach, centre, up);
        let extent = |[low, high]: [Vec3; 2]| {
            let mut lo = Vec3::splat(f32::MAX);
            let mut hi = Vec3::splat(f32::MIN);
            for k in 0..8 {
                let corner = vec3(
                    if k & 1 == 0 { low.x } else { high.x },
                    if k & 2 == 0 { low.y } else { high.y },
                    if k & 4 == 0 { low.z } else { high.z },
                );
                let p = look.transform_point3(corner);
                lo = lo.min(p);
                hi = hi.max(p);
            }
            (lo, hi)
        };
        let (wide_lo, wide_hi) = extent(seen);
        let (deep_lo, deep_hi) = extent([low, high]);
        Mat4::orthographic_rh_gl(
            wide_lo.x,
            wide_hi.x,
            wide_lo.y,
            wide_hi.y,
            -deep_hi.z - 1.0,
            -deep_lo.z + 1.0,
        ) * look
    }

    /// The camera, showing the canvas region `centre ± half` (canvas pixels).
    fn camera(&self, centre: Vec2, half: Vec2) -> Mat4 {
        let v = &self.view;
        let metres = v.half_height * 2.0 / v.canvas[1] as f32;
        let toward = v3(v.toward).normalize();
        let forward = -toward;
        let right = forward.cross(Vec3::Z).normalize();
        let up = right.cross(forward);
        let canvas = vec2(v.canvas[0] as f32, v.canvas[1] as f32);
        let shift = centre - canvas / 2.0;
        let target = v3(v.target) + right * shift.x * metres - up * shift.y * metres;
        let depth = self.draw.depth_range;
        let eye = target
            + toward
                * match v.stand {
                    Stand::Afar => depth,
                    Stand::At(away) => away,
                };
        let (w, h) = (half.x * metres, half.y * metres);
        Mat4::orthographic_rh_gl(-w, w, -h, h, 0.0, depth * 2.0)
            * Mat4::look_at_rh(eye, target, Vec3::Z)
    }

    fn ensure(&mut self, size: [u32; 2]) {
        if self.tone.as_ref().map(|t| t.size) != Some(size) {
            for old in [self.tone.take(), self.ink.take(), self.marked.take()]
                .into_iter()
                .flatten()
            {
                old.drop_now();
            }
            self.tone = Some(target(size, GlFilter::Nearest));
            self.ink = Some(target(size, GlFilter::Nearest));
            self.marked = Some(target(size, GlFilter::Nearest));
        }
    }

    /// Paint `decals` onto the parts they name, in place of any painted
    /// before, drawn as `marking` has it.
    pub fn mark(&mut self, marking: Marking, decals: &[Decal]) -> Result<()> {
        let mut marks = Vec::with_capacity(decals.len());
        for decal in decals {
            let [wide, tall] = decal.pixels;
            if decal.picture.len() != (wide * tall * 4) as usize || wide == 0 || tall == 0 {
                bail!(
                    "a decal's picture is {} bytes, not {wide} × {tall} RGBA",
                    decal.picture.len()
                );
            }
            let (Ok(w), Ok(h)) = (u16::try_from(wide), u16::try_from(tall)) else {
                bail!("a decal's picture is {wide} × {tall}, more than a texture holds");
            };
            let [across, up] = decal.size;
            if across <= 0.0 || up <= 0.0 || decal.depth <= 0.0 {
                bail!(
                    "a decal {across} by {up}, {} deep, covers nothing",
                    decal.depth
                );
            }
            let batches = decal
                .parts
                .iter()
                .map(|part| {
                    self.part_batches
                        .get(part)
                        .copied()
                        .ok_or_else(|| anyhow!("a decal is on part {part}, which is not drawn"))
                })
                .collect::<Result<Vec<usize>>>()?;
            let picture = Texture2D::from_rgba8(w, h, decal.picture);
            picture.set_filter(FilterMode::Linear);
            marks.push(Mark {
                batches,
                at: v3(decal.at).extend(decal.depth),
                right: v3(decal.right).extend(1.0 / across),
                up: v3(decal.up).extend(1.0 / up),
                out: v3(decal.normal),
                picture,
            });
        }
        self.marks = marks;
        self.marking = marking;
        // What is shown was drawn without them.
        self.shown = None;
        Ok(())
    }

    /// Every decal into the marks target, over nothing: each on the parts
    /// it is painted on, reading the tone pass for what is in front.
    fn mark_pass(&self, uniforms: &mut SceneUniforms) {
        let ctx = unsafe { get_internal_gl() }.quad_context;
        let (into, tone) = (
            self.marked.as_ref().expect("ensured"),
            self.tone.as_ref().expect("ensured"),
        );
        ctx.begin_pass(
            Some(into.pass),
            PassAction::Clear {
                color: Some((0.0, 0.0, 0.0, 0.0)),
                depth: Some(1.0),
                stencil: None,
            },
        );
        ctx.apply_pipeline(&self.mark_pipe);
        for mark in &self.marks {
            uniforms.mark_at = mark.at;
            uniforms.mark_right = mark.right;
            uniforms.mark_up = mark.up;
            uniforms.mark_out = mark.out.extend(self.marking.facing);
            ctx.apply_uniforms(UniformsSource::table(&*uniforms));
            for &batch in &mark.batches {
                let batch = &self.batches[batch];
                let Some(drawn) = batch.of(Of::Faces) else {
                    continue;
                };
                ctx.apply_bindings(&Bindings {
                    vertex_buffers: vec![drawn.vertices, batch.instances],
                    index_buffer: drawn.indices,
                    images: vec![tone.colour, mark.picture.raw_miniquad_id()],
                });
                ctx.draw(0, drawn.count, batch.placed);
            }
        }
        ctx.end_render_pass();
    }

    /// Every part into `into`, cleared to `clear` first or drawn over what is
    /// there: its faces, its panes or its lines, reading `image`.
    fn pass<U>(
        &self,
        into: &Target,
        pipe: &Pipeline,
        uniforms: &U,
        clear: Option<[f32; 4]>,
        of: Of,
        image: TextureId,
    ) {
        let ctx = unsafe { get_internal_gl() }.quad_context;
        let action = match clear {
            Some([r, g, b, a]) => PassAction::Clear {
                color: Some((r, g, b, a)),
                depth: Some(1.0),
                stencil: None,
            },
            None => PassAction::Nothing,
        };
        ctx.begin_pass(Some(into.pass), action);
        ctx.apply_pipeline(pipe);
        ctx.apply_uniforms(UniformsSource::table(uniforms));
        for batch in &self.batches {
            let Some(drawn) = batch.of(of) else { continue };
            ctx.apply_bindings(&Bindings {
                vertex_buffers: vec![drawn.vertices, batch.instances],
                index_buffer: drawn.indices,
                images: vec![image],
            });
            ctx.draw(0, drawn.count, batch.placed);
        }
        ctx.end_render_pass();
    }

    /// Draw the three scene passes at `size` pixels, showing canvas region
    /// `centre ± half`, the light travelling `travels` at `strength` of its
    /// full strength, `k` times the size it will be shown at.
    fn render(
        &mut self,
        size: [u32; 2],
        k: u32,
        centre: Vec2,
        half: Vec2,
        travels: Vec3,
        strength: f32,
    ) {
        self.ensure(size);
        unsafe { get_internal_gl() }.flush();
        let seen = self.seen(centre, half);
        let light = self.light_view(travels, seen);
        let toward = v3(self.view.toward).normalize();
        let draw = self.draw;
        let mut uniforms = SceneUniforms {
            view: light,
            light,
            toward: toward.extend(draw.shadow_offset),
            // Blender's diffuse surface gives back the sun's strength over π.
            sun: (-travels).extend(self.light.sun * strength / std::f32::consts::PI),
            shade: vec4(
                self.light.sky,
                self.light.steps[0],
                self.light.steps[1],
                draw.shadow_bias,
            ),
            ground: vec4(self.patches.split, self.patches.scale, 0.0, 0.0),
            map: vec4(
                1.0 / draw.shadow_texels as f32,
                self.light.sky_facing,
                self.light.lamp_steps[0],
                self.light.lamp_steps[1],
            ),
            lamps: self.lamps,
            pane: vec4(
                1.0 / size[0] as f32,
                1.0 / size[1] as f32,
                self.glass.glint_deg.to_radians().cos(),
                draw.line_tolerance / (draw.depth_range * 2.0),
            ),
            grime: vec4(
                self.grime.splash,
                self.grime.ragged,
                self.grime.streaks,
                self.grime.grain,
            ),
            wear: vec4(self.grime.steep, 0.0, 0.0, 0.0),
            // Set for each decal as it is drawn.
            mark_at: Vec4::ZERO,
            mark_right: Vec4::ZERO,
            mark_up: Vec4::ZERO,
            mark_out: Vec4::ZERO,
        };
        let shadow = self.shadow.colour;
        if self.shadow_drawn != Some((travels, seen)) {
            let pipe = &self.shadow_pipe;
            self.pass(
                &self.shadow,
                pipe,
                &uniforms,
                Some([1.0; 4]),
                Of::Faces,
                shadow,
            );
            self.shadow_drawn = Some((travels, seen));
        }
        uniforms.view = self.camera(centre, half);
        let (tone, ink) = (
            self.tone.as_ref().expect("ensured"),
            self.ink.as_ref().expect("ensured"),
        );
        self.pass(
            tone,
            &self.tone_pipe,
            &uniforms,
            Some([0.0; 4]),
            Of::Faces,
            shadow,
        );
        self.mark_pass(&mut uniforms);
        // Panes first into the ink target; the lines are then drawn over them.
        let pipe = &self.glass_pipe;
        self.pass(ink, pipe, &uniforms, Some([0.0; 4]), Of::Panes, tone.colour);

        // The line, scaled down with the picture when it is shown smaller than
        // the canvas, as Blender's is at a smaller render; but not up when it
        // is zoomed in, so a line stays a line.
        let k = k as f32;
        let shown_per_canvas = size[1] as f32 / k / (2.0 * half.y);
        let width = self.line.thickness_px * shown_per_canvas.min(1.0) * k;
        let lines = LineUniforms {
            view: uniforms.view,
            toward: toward.extend(0.0),
            line: vec4(
                width / 2.0 + 0.5,
                size[0] as f32,
                size[1] as f32,
                draw.line_tolerance / (draw.depth_range * 2.0),
            ),
        };
        let pipe = &self.line_pipe;
        self.pass(ink, pipe, &lines, None, Of::Lines, tone.colour);
    }

    /// The whole picture at `size` pixels, showing canvas region
    /// `centre ± half`, the light travelling `sun`, under `grade`: drawn
    /// supersampled and shrunk, into a target the caller draws from (or
    /// reads back). Drawn again only when one of those changes.
    pub fn picture(
        &mut self,
        size: [u32; 2],
        centre: Vec2,
        half: Vec2,
        sun: Vec3,
        grade: &Grade,
    ) -> RenderTarget {
        let asked = Shown {
            size,
            centre,
            half,
            sun,
            grade: *grade,
        };
        if self.send_moved() {
            // Something moved: its shadow and the picture both change.
            self.shown = None;
            self.shadow_drawn = None;
        }
        if let (Some(shown), Some((_, _, small))) = (self.shown, &self.pictures) {
            if shown == asked {
                return small.clone();
            }
        }
        self.shown = Some(asked);
        let draw = self.draw;
        let k = if size[0].max(size[1]) * draw.supersample <= draw.max_target {
            draw.supersample
        } else {
            1
        };
        let big = [size[0] * k, size[1] * k];
        self.render(big, k, centre, half, sun, grade.light);
        if self.pictures.as_ref().map(|p| p.0) != Some(size) {
            let large = render_target(big[0], big[1]);
            large.texture.set_filter(FilterMode::Linear);
            let small = render_target(size[0], size[1]);
            small.texture.set_filter(FilterMode::Linear);
            self.pictures = Some((size, large, small));
        }
        let (_, large, small) = self.pictures.clone().expect("made above");
        let full = vec2(big[0] as f32, big[1] as f32);
        let mut camera = Camera2D::from_display_rect(Rect::new(0.0, 0.0, full.x, full.y));
        camera.render_target = Some(large.clone());
        set_camera(&camera);
        clear_background(BLACK);
        self.composite(full, grade);

        let shown = vec2(size[0] as f32, size[1] as f32);
        let mut camera = Camera2D::from_display_rect(Rect::new(0.0, 0.0, shown.x, shown.y));
        camera.render_target = Some(small.clone());
        set_camera(&camera);
        clear_background(BLACK);
        // A render target drawn into another comes out upside down.
        draw_texture_ex(
            &large.texture,
            0.0,
            0.0,
            WHITE,
            DrawTextureParams {
                dest_size: Some(shown),
                flip_y: true,
                ..Default::default()
            },
        );
        set_default_camera();
        small
    }

    /// Composite the passes into the current macroquad camera, filling
    /// `[0, size]`.
    fn composite(&self, size: Vec2, grade: &Grade) {
        let tone = self.tone.as_ref().expect("render first");
        let ink = self.ink.as_ref().expect("render first");
        let m = &self.composite;
        let [w, h] = tone.size;
        m.set_uniform("texel", vec4(1.0 / w as f32, 1.0 / h as f32, 1.0, 0.0));
        let [tr, tg, tb] = grade.tint;
        m.set_uniform("tint_wash", vec4(tr, tg, tb, grade.wash));
        let [wr, wg, wb] = grade.toward;
        m.set_uniform("toward_lamps", vec4(wr, wg, wb, grade.lamps));
        let [gr, gg, gb] = grade.glow;
        m.set_uniform("glow", vec4(gr, gg, gb, 0.0));
        let [far, near] = grade.lamplight;
        m.set_uniform("lamplight", vec4(far, near, 0.0, 0.0));
        let Glass {
            colour: [cr, cg, cb],
            share,
            glint: [hr, hg, hb],
            glint_share,
            ..
        } = self.glass;
        m.set_uniform("glass", vec4(cr, cg, cb, share));
        m.set_uniform("glint", vec4(hr, hg, hb, glint_share * grade.light));
        let [dr, dg, db] = self.grime.colour;
        m.set_uniform("grime", vec4(dr, dg, db, self.grime.share));
        let [ir, ig, ib] = grade.ink;
        m.set_uniform("ink_colour", vec4(ir, ig, ib, 0.0));
        let [m0, m1, m2, m3] = self.marking.tones;
        m.set_uniform("mark_tones", vec4(m0, m1, m2, m3));
        let marked = self.marked.as_ref().expect("render first");
        m.set_texture("marks", Texture2D::from_miniquad_texture(marked.colour));
        m.set_texture("ink", Texture2D::from_miniquad_texture(ink.colour));
        m.set_texture("palette", self.palette.clone());
        gl_use_material(m);
        draw_texture_ex(
            &Texture2D::from_miniquad_texture(tone.colour),
            0.0,
            0.0,
            WHITE,
            DrawTextureParams {
                dest_size: Some(size),
                ..Default::default()
            },
        );
        gl_use_default_material();
    }
}
