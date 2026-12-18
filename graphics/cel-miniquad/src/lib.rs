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
//! again until the view, the sun or the grade changes, and the shadow only
//! when the sun moves.
//!
//! What the caller decides, as data: what each label is filled with
//! ([`Fill`]), the palette, the camera ([`View`]), the light ([`Light`]), and
//! per picture the sun's direction and the [`Grade`]. Nothing here names a
//! scene.

use std::collections::{BTreeSet, HashMap};

use anyhow::{anyhow, bail, Result};
use kit_mesh::{Label, Mesh};
use kit_parts::{corners, edges, Edge, Line, Placement, Show, Surface};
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
/// Its height: shadow, mid and light tones, then a row whose red is 255 where
/// that surface glows with [`Grade::glow`].
pub const SWATCH_ROWS: u32 = 4;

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
    /// Not drawn, and no neighbour for an ink edge: glass, for now.
    Hidden,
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
}

/// How bright a white diffuse surface is: the sun's strength times how
/// squarely it faces the sun, if the sun reaches it, plus the sky. Below
/// `steps[0]` is shadow, below `steps[1]` mid, and light above.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Light {
    pub sun: f32,
    pub sky: f32,
    pub steps: [f32; 2],
}

/// The colour grade over the tones at one moment, sRGB.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Grade {
    /// Every tone times this, then washed toward `toward` by `wash`.
    pub tint: [f32; 3],
    pub wash: f32,
    pub toward: [f32; 3],
    /// How far glowing surfaces go toward `glow`.
    pub lamps: f32,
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
}

/// A scene to draw: its parts, where they stand, and what everything is.
pub struct Model<'a> {
    pub parts: &'a [Mesh],
    pub placements: &'a [Placement],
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
}

fn scene_uniforms() -> UniformBlockLayout {
    UniformBlockLayout {
        uniforms: vec![
            UniformDesc::new("view", UniformType::Mat4),
            UniformDesc::new("light", UniformType::Mat4),
            UniformDesc::new("toward", UniformType::Float4),
            UniformDesc::new("sun", UniformType::Float4),
            UniformDesc::new("shade", UniformType::Float4),
            UniformDesc::new("ground", UniformType::Float4),
        ],
    }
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
    Lines,
}

impl Batch {
    fn of(&self, of: Of) -> Option<&Drawn> {
        match of {
            Of::Faces => self.faces.as_ref(),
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
    lines: Option<Drawn>,
    instances: BufferId,
    placed: i32,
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

fn scene_pipeline(fragment: &str) -> Result<Pipeline> {
    instanced(
        SCENE_VERTEX,
        fragment,
        ShaderMeta {
            uniforms: scene_uniforms(),
            images: vec!["shadow".to_owned()],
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
    line: Line,
    draw: Draw,
    patches: Patches,
    palette: Texture2D,
    batches: Vec<Batch>,
    triangles: usize,
    lines: usize,
    shadow_pipe: Pipeline,
    tone_pipe: Pipeline,
    line_pipe: Pipeline,
    composite: Material,
    shadow: Target,
    tone: Option<Target>,
    ink: Option<Target>,
    /// The model's extent, without its scenery.
    bounds: [Vec3; 2],
    /// The picture's size, and its supersampled and shown targets.
    pictures: Option<([u32; 2], RenderTarget, RenderTarget)>,
    /// The way the light travelled when the shadow map was last drawn.
    shadow_drawn: Option<Vec3>,
    /// What the shown target holds.
    shown: Option<Shown>,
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
        let mut low = Vec3::splat(f32::MAX);
        let mut high = Vec3::splat(f32::MIN);
        for placement in model.placements {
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
        for (part, instances) in model.parts.iter().zip(placed) {
            if instances.is_empty() {
                continue;
            }
            let mut vertices: Vec<Vertex> = Vec::new();
            let mut indices: Vec<u32> = Vec::new();
            let mut merged: HashMap<[u32; 8], u32> = HashMap::new();
            for (corners, label) in corners(part, &model.surface, &hidden) {
                let ids = match (model.fill)(label) {
                    Fill::Surface(id) => [f32::from(id), 0.0],
                    Fill::Patched([a, b]) => [f32::from(a), f32::from(b)],
                    Fill::Member => [-1.0, 0.0],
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
            if indices.is_empty() && line_indices.is_empty() {
                continue;
            }
            triangles += indices.len() / 3 * instances.len();
            lines += line_indices.len() / 6 * instances.len();
            batches.push(Batch {
                faces: upload(&vertices, &indices)?,
                lines: upload(&line_vertices, &line_indices)?,
                instances: ctx.new_buffer(
                    BufferType::VertexBuffer,
                    BufferUsage::Immutable,
                    BufferSource::slice(&instances),
                ),
                placed: instances.len() as i32,
            });
        }

        let composite = load_material(
            ShaderSource::Glsl {
                vertex: QUAD_VERTEX,
                fragment: COMPOSITE,
            },
            MaterialParams {
                uniforms: ["texel", "tint_wash", "toward_lamps", "glow", "ink_colour"]
                    .iter()
                    .map(|name| UniformDesc::new(name, UniformType::Float4))
                    .collect(),
                textures: vec!["ink".to_owned(), "palette".to_owned()],
                ..Default::default()
            },
        )
        .map_err(|e| anyhow!("the composite shader: {e:?}"))?;

        let side = model.draw.shadow_texels;
        Ok(Self {
            view: model.view,
            light: model.light,
            line: model.line,
            draw: model.draw,
            patches: model.patches,
            palette,
            batches,
            triangles,
            lines,
            shadow_pipe: scene_pipeline(SHADOW)?,
            tone_pipe: scene_pipeline(TONE)?,
            line_pipe: line_pipeline()?,
            composite,
            shadow: target([side, side], GlFilter::Nearest),
            tone: None,
            ink: None,
            bounds: [low, high],
            pictures: None,
            shadow_drawn: None,
            shown: None,
        })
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

    /// The sun's view: an orthographic box round the model, looking the way
    /// the light travels.
    fn light_view(&self, travels: Vec3) -> Mat4 {
        let [low, high] = self.bounds;
        let margin = Vec3::splat(self.draw.shadow_margin);
        let (low, high) = (low - margin, high + margin);
        let centre = (low + high) / 2.0;
        let up = if travels.z.abs() > 0.95 {
            Vec3::Y
        } else {
            Vec3::Z
        };
        let reach = (high - low).length();
        let look = Mat4::look_at_rh(centre - travels * reach, centre, up);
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
        Mat4::orthographic_rh_gl(lo.x, hi.x, lo.y, hi.y, -hi.z - 1.0, -lo.z + 1.0) * look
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
        let eye = target + toward * depth;
        let (w, h) = (half.x * metres, half.y * metres);
        Mat4::orthographic_rh_gl(-w, w, -h, h, 0.0, depth * 2.0)
            * Mat4::look_at_rh(eye, target, Vec3::Z)
    }

    fn ensure(&mut self, size: [u32; 2]) {
        if self.tone.as_ref().map(|t| t.size) != Some(size) {
            for old in [self.tone.take(), self.ink.take()].into_iter().flatten() {
                old.drop_now();
            }
            self.tone = Some(target(size, GlFilter::Nearest));
            self.ink = Some(target(size, GlFilter::Nearest));
        }
    }

    /// Every part into `into`, cleared to `clear` first: its faces, or its
    /// lines, reading `image`.
    fn pass<U>(
        &self,
        into: &Target,
        pipe: &Pipeline,
        uniforms: &U,
        clear: [f32; 4],
        of: Of,
        image: TextureId,
    ) {
        let ctx = unsafe { get_internal_gl() }.quad_context;
        ctx.begin_pass(
            Some(into.pass),
            PassAction::Clear {
                color: Some((clear[0], clear[1], clear[2], clear[3])),
                depth: Some(1.0),
                stencil: None,
            },
        );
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
    /// `centre ± half`, the light travelling `travels`, `k` times the size it
    /// will be shown at.
    fn render(&mut self, size: [u32; 2], k: u32, centre: Vec2, half: Vec2, travels: Vec3) {
        self.ensure(size);
        unsafe { get_internal_gl() }.flush();
        let light = self.light_view(travels);
        let toward = v3(self.view.toward).normalize();
        let draw = self.draw;
        let mut uniforms = SceneUniforms {
            view: light,
            light,
            toward: toward.extend(draw.shadow_offset),
            // Blender's diffuse surface gives back the sun's strength over π.
            sun: (-travels).extend(self.light.sun / std::f32::consts::PI),
            shade: vec4(
                self.light.sky,
                self.light.steps[0],
                self.light.steps[1],
                draw.shadow_bias,
            ),
            ground: vec4(self.patches.split, self.patches.scale, 0.0, 0.0),
        };
        let shadow = self.shadow.colour;
        if self.shadow_drawn != Some(travels) {
            let pipe = &self.shadow_pipe;
            self.pass(&self.shadow, pipe, &uniforms, [1.0; 4], Of::Faces, shadow);
            self.shadow_drawn = Some(travels);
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
            [0.0; 4],
            Of::Faces,
            shadow,
        );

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
        self.pass(ink, pipe, &lines, [0.0; 4], Of::Lines, tone.colour);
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
        self.render(big, k, centre, half, sun);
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
        let [ir, ig, ib] = grade.ink;
        m.set_uniform("ink_colour", vec4(ir, ig, ib, 0.0));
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
