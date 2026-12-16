//! The DOM text sink — a web build hands its text to the browser.
//!
//! On wasm32 only, and on by default for a page that includes the plugin (`?text=canvas` opts
//! out; answered by
//! `js/text.js`), every run [`crate::draw_run`] would draw on the screen is
//! collected instead of rasterised, and once a frame [`flush`] ships them to the
//! page, where they become positioned spans over the canvas. macroquad keeps the
//! layout — where each run goes, how big, what colour, what clips it — and the
//! browser draws the glyphs: hinting, real font fallback, zoom, selection and
//! screen readers come with it.
//!
//! **Occlusion.** The spans sit above the whole canvas, so nothing the canvas
//! paints afterwards can hide them. A surface drawn over content says so with
//! [`cover`]: in draw order, it dims (a scrim) or hides and clips (a card, a
//! toast, a tape) the runs collected before it, and never those after it — the
//! same rule the text [`report`](crate::report) applies, through
//! [`crate::cover`]. The kit's sheets, wallet modal and toasts call it; an app's
//! own fixed overlays do too.
//!
//! Text drawn into a render target (a baked face, a capture, a pixel game's
//! overlay pass) is never sunk: it is part of a texture, not the screen. Native
//! builds never sink, so goldens and the text report draw as before.
//!
//! The frame goes over as one string through the miniquad plugin bridge (no
//! wasm-bindgen: miniquad's gl.js cannot host it). One run a line, its fields
//! tab-separated, positions normalised to the canvas (0..1) so the page scales
//! them by the canvas's CSS size:
//!
//! ```text
//! left  top  width  height  size  family  rrggbbaa  clip  text
//! ```
//!
//! `size` is the font size as a share of the canvas height, `family` is `m`
//! (monospace), `b` (the body face) or `p` (proportional), followed by `h` when
//! the run is part of a press's name, and `clip` is `l,t,r,b` normalised, or
//! `-` for none.
//!
//! **Presses.** Ahead of the runs, one line for each press a widget offered
//! ([`press`]) that has text on it, at what shows of it:
//!
//! ```text
//! P  left  top  width  height  name
//! ```
//!
//! The page lays a focusable button there, named `name`, for a screen reader
//! and the keyboard; the runs flagged `h` are that name, so a screen reader
//! hears the button rather than the words twice. See [`crate::press`].

use macroquad::prelude::*;

use crate::report;
use crate::style::TextStyle;

/// The page script that draws the frames: stamp it into the bundle's `web/`.
pub const PLUGIN_JS: &str = include_str!("../js/text.js");

#[cfg(target_arch = "wasm32")]
mod imp {
    use std::cell::RefCell;
    use std::fmt::Write as _;

    use macroquad::prelude::*;
    use sapp_jsutils::JsObject;

    use crate::cover::{self, Effect};
    use crate::style::TextStyle;

    #[link(wasm_import_module = "env")]
    unsafe extern "C" {
        fn mqtext_enabled() -> u32;
        fn mqtext_font(family: JsObject, bytes: JsObject);
        fn mqtext_frame(frame: JsObject);
    }

    /// Plugin handshake for gl.js: the page script's `version` must match.
    /// 2: presses (`P` records) and the `h` family flag. 3: `mqtext_emoji`.
    #[unsafe(no_mangle)]
    extern "C" fn mqtext_crate_version() -> u32 {
        3
    }

    /// A press a widget offered this frame, in canvas fractions.
    struct Press {
        rect: Rect,
        clip: Option<Rect>,
        hidden: bool,
    }

    /// Which of the page's font families a run is drawn in. The sink is
    /// handed fonts, not names, so it tells them apart by their glyph widths.
    #[derive(Clone, Copy, PartialEq)]
    pub enum Family {
        /// The app's proportional face, and any font never registered.
        Proportional,
        /// Its lighter body cut.
        Body,
        Mono,
    }

    impl Family {
        /// The name the page registers the face under.
        fn css(self) -> &'static str {
            match self {
                Self::Proportional => "mq-p",
                Self::Body => "mq-b",
                Self::Mono => "mq-m",
            }
        }

        /// The run record's family field. A page script older than the body
        /// face reads anything but `m` as proportional.
        fn code(self) -> char {
            match self {
                Self::Proportional => 'p',
                Self::Body => 'b',
                Self::Mono => 'm',
            }
        }
    }

    /// One run, in canvas fractions, until the frame ships.
    struct Run {
        rect: Rect,
        size: f32,
        family: Family,
        rgb: [u8; 3],
        alpha: f32,
        clip: Option<Rect>,
        text: String,
        hidden: bool,
    }

    #[derive(Default)]
    struct Sink {
        /// Asked of the page once, on first use.
        enabled: Option<bool>,
        /// The app has handed the page its proportional face: the opt-in. An app that never
        /// does keeps canvas text, whatever the page allows: the browser would otherwise
        /// draw it in a fallback face. Its body and mono faces alone do not opt it in, for
        /// the same reason: every run in the main face would come out in the fallback.
        registered: bool,
        /// Faces handed over before the opt-in (or before the page was asked), sent with it.
        pending: Vec<(Family, Vec<u8>)>,
        runs: Vec<Run>,
        presses: Vec<Press>,
        /// Boxes the page already has a real element over (a field, a page button): no press
        /// button goes there, and their words are left to that element.
        handled: Vec<Rect>,
        /// The `i`/`M` width pair of each registered monospace or body font,
        /// at 32, and the family it is.
        faces: Vec<((f32, f32), Family)>,
    }

    thread_local! {
        static SINK: RefCell<Sink> = RefCell::new(Sink::default());
    }

    /// The page draws the text: it allows it (`text.js`, on unless `?text=canvas`) and the app has
    /// registered its fonts. Opt-in per app, so a kit change never moves an app that has not.
    pub fn active() -> bool {
        SINK.with_borrow_mut(|s| {
            s.registered
                && *s
                    .enabled
                    .get_or_insert_with(|| unsafe { mqtext_enabled() } == 1)
        })
    }

    pub fn register_font(font: &Font, bytes: &[u8], family: Family) {
        if family != Family::Proportional {
            let pair = signature(Some(font));
            SINK.with_borrow_mut(|s| s.faces.push((pair, family)));
        }
        // Held until the proportional face opts the app in, then sent together, so the
        // order an app registers its faces in does not matter.
        let ready = SINK.with_borrow_mut(|s| {
            s.pending.push((family, bytes.to_vec()));
            if family == Family::Proportional {
                s.registered = true;
            }
            s.registered
        });
        if ready && active() {
            let faces = SINK.with_borrow_mut(|s| std::mem::take(&mut s.pending));
            for (family, bytes) in faces {
                unsafe { mqtext_font(JsObject::string(family.css()), JsObject::buffer(&bytes)) };
            }
        }
    }

    fn signature(font: Option<&Font>) -> (f32, f32) {
        (
            measure_text("i", font, 32, 1.0).width,
            measure_text("M", font, 32, 1.0).width,
        )
    }

    /// Whether the current pass draws to the screen rather than a texture.
    fn on_screen() -> bool {
        // SAFETY: macroquad's own escape hatch to its GL state, read between
        // draws on the drawing thread.
        let gl = unsafe { get_internal_gl() };
        gl.quad_gl.get_active_render_pass().is_none()
    }

    fn projection() -> Mat4 {
        // SAFETY: as above.
        unsafe { get_internal_gl() }.quad_gl.get_projection_matrix()
    }

    fn to_canvas(p: Mat4, x: f32, y: f32) -> Vec2 {
        let ndc = p.project_point3(vec3(x, y, 0.0));
        vec2((ndc.x + 1.0) * 0.5, (1.0 - ndc.y) * 0.5)
    }

    /// `r`, in the current camera's units, as a rectangle of canvas fractions.
    fn rect_to_canvas(p: Mat4, r: Rect) -> Rect {
        let a = to_canvas(p, r.x, r.y);
        let b = to_canvas(p, r.right(), r.bottom());
        let (lo, hi) = (a.min(b), a.max(b));
        Rect::new(lo.x, lo.y, hi.x - lo.x, hi.y - lo.y)
    }

    pub fn take(
        text: &str,
        style: &TextStyle,
        rect: Rect,
        size: f32,
        alpha: f32,
        clips: &[Rect],
    ) -> bool {
        if !active() || !on_screen() {
            return false;
        }
        let p = projection();
        let size_n = (to_canvas(p, 0.0, size).y - to_canvas(p, 0.0, 0.0).y).abs();
        let clip = clips.iter().fold(None::<Rect>, |acc, c| {
            let c = rect_to_canvas(p, *c);
            Some(match acc {
                Some(a) => a.intersect(c).unwrap_or(Rect::new(c.x, c.y, 0.0, 0.0)),
                None => c,
            })
        });
        let c = style.color;
        let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        SINK.with_borrow_mut(|s| {
            let drawn = signature(style.font.as_ref());
            let family = s
                .faces
                .iter()
                .find(|(pair, _)| *pair == drawn)
                .map_or(Family::Proportional, |(_, family)| *family);
            s.runs.push(Run {
                rect: rect_to_canvas(p, rect),
                size: size_n,
                family,
                rgb: [byte(c.r), byte(c.g), byte(c.b)],
                alpha: c.a * alpha,
                clip,
                // A run is one line; a stray tab or newline would split the record.
                text: text
                    .chars()
                    .map(|ch| match ch {
                        '\t' | '\n' | '\r' => ' ',
                        ch => ch,
                    })
                    .collect(),
                hidden: false,
            });
        });
        true
    }

    pub fn press(rect: Rect, clips: &[Rect]) {
        if !active() || !on_screen() {
            return;
        }
        let p = projection();
        let clip = clips.iter().fold(None::<Rect>, |acc, c| {
            let c = rect_to_canvas(p, *c);
            Some(match acc {
                Some(a) => a.intersect(c).unwrap_or(Rect::new(c.x, c.y, 0.0, 0.0)),
                None => c,
            })
        });
        let rect = rect_to_canvas(p, rect);
        SINK.with_borrow_mut(|s| {
            s.presses.push(Press {
                rect,
                clip,
                hidden: false,
            })
        });
    }

    pub fn handled(rect: Rect) {
        if !active() || !on_screen() {
            return;
        }
        let rect = rect_to_canvas(projection(), rect);
        SINK.with_borrow_mut(|s| s.handled.push(rect));
    }

    pub fn cover(rect: Rect, opacity: f32) {
        if !active() || !on_screen() || opacity <= 0.0 {
            return;
        }
        let area = rect_to_canvas(projection(), rect);
        SINK.with_borrow_mut(|s| {
            for run in s.runs.iter_mut().filter(|r| !r.hidden) {
                match cover::effect(run.rect, run.clip, area, opacity) {
                    Effect::Clear => {}
                    Effect::Hidden => run.hidden = true,
                    Effect::Clip(strip) => run.clip = Some(strip),
                    Effect::Dim(k) => run.alpha *= k,
                }
            }
            // A press under a scrim cannot be pressed (the sheet over it takes the tap), so a
            // dimmed one goes as surely as a hidden one.
            for press in s.presses.iter_mut().filter(|p| !p.hidden) {
                match cover::effect(press.rect, press.clip, area, opacity) {
                    Effect::Clear => {}
                    Effect::Hidden | Effect::Dim(_) => press.hidden = true,
                    Effect::Clip(strip) => press.clip = Some(strip),
                }
            }
        });
    }

    /// What of `rect` shows inside `clip`, if anything.
    fn visible(rect: Rect, clip: Option<Rect>) -> Option<Rect> {
        let v = match clip {
            Some(c) => rect.intersect(c)?,
            None => rect,
        };
        (v.w > 0.0 && v.h > 0.0).then_some(v)
    }

    pub fn flush() -> u32 {
        if !active() {
            return 0;
        }
        let (runs, presses, handled) = SINK.with_borrow_mut(|s| {
            (
                std::mem::take(&mut s.runs),
                std::mem::take(&mut s.presses),
                std::mem::take(&mut s.handled),
            )
        });
        let runs: Vec<Run> = runs
            .into_iter()
            .filter(|r| !r.hidden && r.alpha > 0.004)
            .collect();
        // Presses are named by what shows of the runs drawn on them; see `crate::press`.
        let boxes: Vec<Rect> = presses
            .iter()
            .filter(|p| !p.hidden && !crate::press::is_handled(p.rect, &handled))
            .filter_map(|p| visible(p.rect, p.clip))
            .collect();
        let seen: Vec<(Rect, &str)> = runs
            .iter()
            .map(|r| (visible(r.rect, r.clip).unwrap_or(r.rect), r.text.as_str()))
            .collect();
        let named = crate::press::name_presses(&boxes, &seen);
        let mut frame = String::with_capacity(runs.len() * 80 + named.presses.len() * 60);
        let mut sent = 0;
        for (r, name) in &named.presses {
            let _ = writeln!(
                frame,
                "P\t{:.5}\t{:.5}\t{:.5}\t{:.5}\t{name}",
                r.x, r.y, r.w, r.h
            );
        }
        for (run, claimed) in runs.iter().zip(&named.claimed) {
            let r = run.rect;
            let a = (run.alpha.clamp(0.0, 1.0) * 255.0).round() as u8;
            let _ = write!(
                frame,
                "{:.5}\t{:.5}\t{:.5}\t{:.5}\t{:.5}\t{}{}\t{:02x}{:02x}{:02x}{a:02x}\t",
                r.x,
                r.y,
                r.w,
                r.h,
                run.size,
                run.family.code(),
                // `h`: part of a press's name, so hidden from a screen reader.
                if *claimed { "h" } else { "" },
                run.rgb[0],
                run.rgb[1],
                run.rgb[2],
            );
            match run.clip {
                Some(c) => {
                    let _ = write!(
                        frame,
                        "{:.5},{:.5},{:.5},{:.5}\t",
                        c.x,
                        c.y,
                        c.right(),
                        c.bottom()
                    );
                }
                None => frame.push_str("-\t"),
            }
            frame.push_str(&run.text);
            frame.push('\n');
            sent += 1;
        }
        unsafe { mqtext_frame(JsObject::string(&frame)) };
        sent
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod imp {
    use macroquad::prelude::*;

    use crate::style::TextStyle;

    pub fn active() -> bool {
        false
    }

    #[derive(Clone, Copy)]
    pub enum Family {
        Proportional,
        Body,
        Mono,
    }

    pub fn register_font(_: &Font, _: &[u8], _: Family) {}

    pub fn take(_: &str, _: &TextStyle, _: Rect, _: f32, _: f32, _: &[Rect]) -> bool {
        false
    }

    pub fn cover(_: Rect, _: f32) {}

    pub fn press(_: Rect, _: &[Rect]) {}

    pub fn handled(_: Rect) {}

    pub fn flush() -> u32 {
        0
    }
}

/// The page already has a real element over `rect` this frame (a text field's
/// input, a page button): a press offered there gets no button of its own, so
/// the keyboard does not stop twice. Called by `macroquad-app`'s keyboard as it
/// places those elements.
pub fn handled(rect: Rect) {
    imp::handled(rect);
}

/// Something a widget offers to be pressed this frame, over `rect` in the
/// current camera's units: called by `macroquad_widgets::Painter::tapped` and
/// `interact`, so an app never calls it. The page lays a real, focusable
/// button over it, named by the text drawn on it ([`crate::press`]), for a
/// screen reader and a keyboard; activating that button taps the canvas at its
/// centre. A no-op natively and when the page draws no text.
pub fn press(rect: Rect) {
    imp::press(rect, &report::clips());
}

/// Whether text goes to the page this run: a web build whose page asked.
pub fn active() -> bool {
    imp::active()
}

/// Give the page a font the app draws with, by its bytes, so the browser
/// draws the same face. `mono` marks the monospace one: the sink tells the
/// two apart by their glyph widths, and the page names them `mq-m` and `mq-p`.
/// A no-op natively and when the page has not asked for DOM text.
///
/// The proportional face (`mono = false`) is the app's opt-in to DOM text:
/// until it is registered every run stays on the canvas, and a mono or body
/// face registered first is held and sent with it.
pub fn register_font(font: &Font, bytes: &[u8], mono: bool) {
    let family = match mono {
        true => imp::Family::Mono,
        false => imp::Family::Proportional,
    };
    imp::register_font(font, bytes, family);
}

/// Give the page the app's body face — the lighter cut
/// `macroquad_widgets::Painter::with_body` draws captions and prose in — so
/// the browser draws those runs in it too, as `mq-b`. Without it they reach
/// the page as proportional runs and come out in the bold face, at a width
/// the canvas never measured. A no-op natively and when the page has not
/// asked for DOM text.
///
/// It does not opt the app in on its own: an app with canvas text can name
/// its body face without the page taking its text over and drawing the
/// main face in a fallback. [`register_font`] with the proportional face is
/// the opt-in; this face is sent with it.
pub fn register_body_font(font: &Font, bytes: &[u8]) {
    imp::register_font(font, bytes, imp::Family::Body);
}

/// A surface drawn over everything drawn before it, at `opacity`, over `rect`
/// in the current camera's units: a sheet's scrim and card, a toast, a fixed
/// tape. Call it as the surface is painted, before its own text.
///
/// Text drawn before it and under it is dimmed (a translucent cover) or hidden
/// and clipped (an opaque one), both in the DOM sink and in the text report;
/// text drawn after it is untouched. On a canvas the surface already paints
/// over what is under it, so this changes nothing a native capture shows.
pub fn cover(rect: Rect, opacity: f32) {
    imp::cover(rect, opacity);
    report::cover(rect, opacity);
}

/// Take a run for the page instead of drawing it: true when taken. `rect` is
/// the run's box and `size` its font size, both in the current camera's
/// units; `clips` the clips in force, outermost first.
pub(crate) fn take(
    text: &str,
    style: &TextStyle,
    rect: Rect,
    size: f32,
    alpha: f32,
    clips: &[Rect],
) -> bool {
    imp::take(text, style, rect, size, alpha, clips)
}

/// Ship this frame's runs to the page: once a frame, after the last text.
/// Returns how many runs went.
pub fn flush() -> u32 {
    imp::flush()
}

#[cfg(test)]
mod tests {
    /// gl.js refuses a plugin whose `version` is not the crate's: the two move together, and
    /// the page script reads the records this crate writes.
    #[test]
    fn the_page_script_is_the_version_that_reads_presses() {
        let js = super::PLUGIN_JS;
        assert!(
            js.contains("miniquad_add_plugin({ register_plugin, version: 3, name: 'mqtext' });")
        );
        assert!(
            js.contains("importObject.env.mqtext_emoji = mqtext_emoji;"),
            "the emoji pictures are drawn by the page"
        );
        assert!(js.contains("if (f[0] === 'P')"), "press records unread");
        assert!(js.contains("f[5][1] === 'h'"), "the name flag unread");
        assert!(
            js.contains("pointer-events:none"),
            "a press button must not take the finger"
        );
    }

    /// The `font` shorthand resets `line-height`. A span whose face changes while its line
    /// height does not must have the height written again, or it sits a few pixels low.
    #[test]
    fn writing_a_font_forgets_the_line_height_written_before() {
        assert!(super::PLUGIN_JS.contains("if (key === 'font') delete span._v.lineHeight;"));
    }
}
