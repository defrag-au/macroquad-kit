//! `Painter` — the thin draw surface widgets render through. Carries the host's
//! fonts (proportional + mono, and optionally a lighter body face), the active
//! [`Theme`], and this frame's tap, and offers the primitives widgets need
//! (text, button, progress, rounded rect, hit-test). Deliberately tiny — a
//! widget toolkit, not a UI framework.

use macroquad::prelude::*;
use macroquad_text::{Align, TextStyle, draw_run, measure_run, report};
use ui_theme::{TextRole, TextSize};

use crate::theme::{self, Theme};

/// Which of the painter's faces a piece of text is set in.
///
/// A choice with three answers, so it is an enum and not a `mono: bool` beside
/// a `body: bool`: every text call the painter has comes in one of these, and
/// [`Painter::draw_as`], [`Painter::measure_as`] and their siblings take the
/// face as a value for code that holds it as data (a [`Line`], a note's line).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Face {
    /// The proportional face, what [`Painter::text`] draws: headings, labels,
    /// buttons. Apps load a bold cut here.
    #[default]
    Display,
    /// The body face, what [`Painter::body`] draws: captions, secondary
    /// lines, prose. A regular cut where the host supplied one
    /// ([`Painter::with_body`]); the display face otherwise.
    Body,
    /// The monospace face, what [`Painter::mono`] draws: hashes and
    /// fixed-width data.
    Mono,
}

pub struct Painter<'a> {
    /// Proportional font — UI chrome (headings, labels, buttons).
    pub font: Option<&'a Font>,
    /// Monospace font — hashes / fixed-width data, so columns of hex align.
    pub mono: Option<&'a Font>,
    /// Body font — captions, secondary lines and prose, in a lighter cut than
    /// [`Painter::font`]. `None` (the default) draws them in `font`, so a host
    /// that supplies none looks exactly as it did; see [`Painter::with_body`].
    pub body: Option<&'a Font>,
    /// Active palette — widgets read `p.theme.*`; swap to re-skin everything.
    pub theme: Theme,
    /// Where the user tapped/clicked this frame, if anywhere (see [`frame_tap`]).
    pub tap: Option<Vec2>,
    /// Device pixels per unit where widgets land; see [`Painter::pixel_scale`].
    px: f32,
    /// Seconds on the host's clock; see [`Painter::at_time`].
    now: f64,
    /// Whether what this painter draws can be pressed now, so the mouse over it shows the
    /// pointer. Off for a screen under a modal ([`Painter::untapped`], [`Painter::inert`]).
    pressable: bool,
}

/// Per-frame interaction state for a rect — for building custom interactive
/// elements (icon rows etc.) without re-deriving it. See [`Painter::interact`].
pub struct Hit {
    pub hover: bool,
    pub pressed: bool,
    pub clicked: bool,
}

impl<'a> Painter<'a> {
    pub fn new(
        font: Option<&'a Font>,
        mono: Option<&'a Font>,
        theme: Theme,
        tap: Option<Vec2>,
    ) -> Self {
        let px = screen_dpi_scale();
        // Kept in step for `draw_rounded_rect` and the shape helpers, which are
        // free functions and have no painter to ask. Every call site builds its
        // painter immediately before drawing.
        crate::sdf::set_px(px);
        Self {
            font,
            mono,
            body: None,
            theme,
            tap,
            px,
            now: get_time(),
            pressable: true,
        }
    }

    /// Give the painter a body face: a regular-weight cut of the proportional
    /// family, for the captions, secondary lines and prose that
    /// [`Painter::body`] and its siblings draw.
    ///
    /// Apps load a bold cut into [`Painter::font`], which is right for a
    /// heading and a button and heavy for a 12 pt caption. With no body face
    /// (`None`, or never calling this) the body calls draw in `font`, so a
    /// widget can ask for the body face without knowing whether its host has
    /// one, and a face still in flight costs nothing but its weight.
    pub fn with_body(mut self, body: Option<&'a Font>) -> Self {
        self.body = body;
        self
    }

    /// The same painter — its fonts, theme, pixel scale and clock — with `tap`
    /// as this frame's tap: for a list whose scroll decides whether the tap
    /// was a press at all. Rebuilding one with [`Painter::new`] drops the body
    /// face and the pixel scale.
    pub fn with_tap(&self, tap: Option<Vec2>) -> Painter<'a> {
        Painter {
            font: self.font,
            mono: self.mono,
            body: self.body,
            theme: self.theme,
            tap,
            px: self.px,
            now: self.now,
            pressable: self.pressable,
        }
    }

    /// What this painter draws cannot be pressed now — a screen under a modal, drawn with no
    /// tap — so the mouse over its buttons keeps the arrow.
    pub fn inert(mut self) -> Self {
        self.pressable = false;
        self
    }

    /// Whether what this painter draws can be pressed now: `false` for a screen under a
    /// modal ([`Painter::untapped`], [`Painter::inert`]). A widget the page backs with an
    /// element of its own (a field's `<input>`) leaves the element out while it is not,
    /// or the element, over the canvas, takes the taps meant for the modal.
    pub fn pressable(&self) -> bool {
        self.pressable
    }

    /// Device pixels per unit where these widgets are drawn: the screen's DPI
    /// scale (the default) for widgets drawn in screen points, times the
    /// camera's zoom for widgets drawn in a game's design units. Text
    /// rasterises at that size, so it stays sharp under any camera.
    pub fn pixel_scale(mut self, px: f32) -> Self {
        self.px = px;
        crate::sdf::set_px(px);
        self
    }

    /// The time animated widgets (a pending pulse, a spinner) read, in
    /// seconds. Defaults to macroquad's clock; a host on a fixed clock — a
    /// capture at an exact moment — passes its own, so the pulse is the same
    /// in every run.
    pub fn at_time(mut self, seconds: f64) -> Self {
        self.now = seconds;
        self
    }

    /// The time animated widgets read: see [`Painter::at_time`].
    pub fn time(&self) -> f64 {
        self.now
    }

    /// The same painter with no tap: its fonts, theme, pixel scale and clock,
    /// for drawing something this frame's tap must not press — a screen under
    /// a modal, a sheet in the frame it opens.
    pub fn untapped(&self) -> Painter<'a> {
        Painter {
            font: self.font,
            mono: self.mono,
            body: self.body,
            theme: self.theme,
            tap: None,
            px: self.px,
            now: self.now,
            pressable: false,
        }
    }

    /// Point size for a step of the type ramp — **the one way a widget gets a
    /// size**.
    ///
    /// `p.text(label, x, y, p.size(TextSize::Base), col)` is the blessed shape;
    /// `tests/text_sizes.rs` rejects a bare literal in that position. The ramp
    /// is the theme's, so a host that opens it out
    /// ([`Theme::with_text_scale`](crate::Theme::with_text_scale)) moves every
    /// widget at once — which a literal can never do.
    pub fn size(&self, step: TextSize) -> f32 {
        self.theme.text_size(step)
    }

    /// Point size for a text ROLE. Prefer this when the call site knows what
    /// its text *is* — that is information a step cannot carry.
    pub fn role(&self, role: TextRole) -> f32 {
        self.theme.role_size(role)
    }

    /// The pixel scale this painter draws at: device pixels per point. Text
    /// uses it to rasterise; a glyph drawn by a host's own face needs it for
    /// the same reason.
    pub fn scale(&self) -> f32 {
        self.px
    }

    pub fn text(&self, s: &str, x: f32, y: f32, size: f32, color: Color) {
        self.draw_in(self.font, s, x, y, size, color);
    }

    /// Draw fixed-width data (a tx hash, an amount) in the monospace font.
    pub fn mono(&self, s: &str, x: f32, y: f32, size: f32, color: Color) {
        self.draw_in(self.mono, s, x, y, size, color);
    }

    /// Draw secondary copy (a caption, a subtitle, a sentence of prose) in the
    /// body face, on the baseline `y`.
    ///
    /// The lighter cut where the host supplied one ([`Painter::with_body`]),
    /// the proportional face otherwise. Measure it with
    /// [`Painter::measure_body`]: the two cuts have different widths.
    pub fn body(&self, s: &str, x: f32, y: f32, size: f32, color: Color) {
        self.draw_in(self.face_font(Face::Body), s, x, y, size, color);
    }

    /// The font behind `face`: the body face falls back to the proportional
    /// one, so draw and measure agree whether or not a host supplied it.
    fn face_font(&self, face: Face) -> Option<&'a Font> {
        match face {
            Face::Display => self.font,
            Face::Body => self.body.or(self.font),
            Face::Mono => self.mono,
        }
    }

    // ── By face ─────────────────────────────────────────────────────────────
    //
    // The same calls with the face as a value, for code that holds it as data
    // (a `Line`, a note's line) and would otherwise match on it at every
    // measure and every draw. Each named method above and below is one of
    // these with its face fixed.

    /// Draw `s` in `face` on the baseline `y`: [`Painter::text`],
    /// [`Painter::body`] or [`Painter::mono`], chosen by value.
    pub fn draw_as(&self, face: Face, s: &str, x: f32, y: f32, size: f32, color: Color) {
        self.draw_in(self.face_font(face), s, x, y, size, color);
    }

    /// Measure `s` as [`Painter::draw_as`] draws it in `face`.
    pub fn measure_as(&self, face: Face, s: &str, size: f32) -> TextDimensions {
        self.measure_in(self.face_font(face), s, size)
    }

    /// [`Painter::fit`] in `face`.
    pub fn fit_as(&self, face: Face, s: &str, size: f32, max_w: f32) -> String {
        self.fit_in(self.face_font(face), s, size, max_w)
    }

    /// [`Painter::wrap`] in `face`.
    pub fn wrap_as(&self, face: Face, s: &str, size: f32, max_w: f32) -> Vec<String> {
        wrap_words(s, |line| self.measure_as(face, line, size).width <= max_w)
    }

    /// Height of a capital above the baseline in `face`.
    pub fn cap_height_as(&self, face: Face, size: f32) -> f32 {
        self.measure_as(face, "H", size).offset_y
    }

    /// Baseline for text whose visual top sits at `top` — for top-anchored
    /// (box) layouts. Uses the `"Ag"` reference so it's string-independent.
    pub fn top_baseline(&self, top: f32, size: f32) -> f32 {
        top + self.measure("Ag", size).offset_y
    }

    /// Draw proportional text with its top at `top` (left-aligned at `x`).
    pub fn text_top(&self, s: &str, x: f32, top: f32, size: f32, color: Color) {
        self.text(s, x, self.top_baseline(top, size), size, color);
    }

    /// Body text with its top at `top` (left-aligned at `x`): the body twin of
    /// [`Painter::text_top`], on the same line box.
    ///
    /// Placed as `text_top` places it (by the `"Ag"` line, not by the
    /// capitals as [`Painter::mono_top`] is), so a caption moved from one to
    /// the other changes weight and does not move.
    pub fn body_top(&self, s: &str, x: f32, top: f32, size: f32, color: Color) {
        let base = top + self.measure_body("Ag", size).offset_y;
        self.body(s, x, base, size, color);
    }

    /// Through `macroquad-text`: drawn at exactly `size` (macroquad alone
    /// would truncate 10.5 to 10), rasterised at [`Painter::pixel_scale`],
    /// held back a frame by a host's glyph gate, and recorded for capture
    /// reports.
    fn draw_in(&self, font: Option<&Font>, s: &str, x: f32, y: f32, size: f32, color: Color) {
        let style = TextStyle::new(font.cloned(), size, color);
        draw_run(s, &style, vec2(x, y), self.px, 1.0);
    }

    fn measure_in(&self, font: Option<&Font>, s: &str, size: f32) -> TextDimensions {
        measure_run(s, &TextStyle::new(font.cloned(), size, WHITE), self.px)
    }

    /// Measure in the PROPORTIONAL face — what [`Painter::text`] draws.
    ///
    /// Named explicitly because the asymmetry bites: anything drawn with
    /// [`Painter::mono`] must be measured with [`Painter::measure_mono`], and
    /// getting it wrong fails SILENTLY. Monospace is wider per character, so
    /// measuring it here under-reports, and two independently placed strings
    /// quietly overlap instead of erroring.
    pub fn measure(&self, s: &str, size: f32) -> TextDimensions {
        self.measure_in(self.font, s, size)
    }

    /// Measure in the MONOSPACE face — what [`Painter::mono`] draws.
    ///
    /// Without this a widget can only measure half the text it can draw, which
    /// makes right-aligning or fitting a hash, a price or any fixed-width
    /// figure a guess. See [`Painter::measure`] for why the guess is silent.
    pub fn measure_mono(&self, s: &str, size: f32) -> TextDimensions {
        self.measure_in(self.mono, s, size)
    }

    /// Measure in the BODY face — what [`Painter::body`] draws.
    ///
    /// The same trap as [`Painter::measure_mono`], the other way round: a
    /// regular cut is narrower than the bold one, so body text measured with
    /// [`Painter::measure`] over-reports. A right-aligned caption then stops
    /// short of its edge and a fitted one is cut with room to spare, and
    /// neither is an error. With no body face supplied the two agree.
    pub fn measure_body(&self, s: &str, size: f32) -> TextDimensions {
        self.measure_as(Face::Body, s, size)
    }

    /// `s`, cut with an ellipsis to fit `max_w` in the proportional face.
    ///
    /// The one cut every host was writing for itself — seven copies across the
    /// two estates, each with its own idea of where the ellipsis goes. A label
    /// too long for its box is shortened, never allowed to run over its
    /// neighbour; an empty result is a label with no room at all.
    pub fn fit(&self, s: &str, size: f32, max_w: f32) -> String {
        self.fit_in(self.font, s, size, max_w)
    }

    /// [`Painter::fit`] in the monospace face.
    pub fn fit_mono(&self, s: &str, size: f32, max_w: f32) -> String {
        self.fit_in(self.mono, s, size, max_w)
    }

    /// [`Painter::fit`] in the body face.
    pub fn fit_body(&self, s: &str, size: f32, max_w: f32) -> String {
        self.fit_as(Face::Body, s, size, max_w)
    }

    fn fit_in(&self, font: Option<&Font>, s: &str, size: f32, max_w: f32) -> String {
        if self.measure_in(font, s, size).width <= max_w {
            return s.to_string();
        }
        let mut out = String::new();
        for ch in s.chars() {
            let mut candidate = out.clone();
            candidate.push(ch);
            candidate.push('…');
            if self.measure_in(font, &candidate, size).width > max_w {
                break;
            }
            out.push(ch);
        }
        out.push('…');
        // A cut the kit made, not a symptom a report should flag.
        report::fitted(&out);
        out
    }

    /// `s` broken into lines no wider than `max_w` in the proportional face:
    /// at spaces, and inside a word only when one word (a URL in an error, a
    /// stake address) is wider than a whole line.
    ///
    /// The wrap every host was writing for itself — three copies across the
    /// staking site and the holder app, one of them unable to break a long
    /// word. Draw the lines with [`Painter::text_in`] or [`Painter::stack_in`].
    pub fn wrap(&self, s: &str, size: f32, max_w: f32) -> Vec<String> {
        wrap_words(s, |line| self.measure(line, size).width <= max_w)
    }

    /// [`Painter::wrap`] in the body face: prose broken for
    /// [`Painter::body_in`] or a [`Line::body`] stack. A paragraph wrapped
    /// with `wrap` and drawn in the body face breaks early, by the width the
    /// bold cut would have needed.
    pub fn wrap_body(&self, s: &str, size: f32, max_w: f32) -> Vec<String> {
        self.wrap_as(Face::Body, s, size, max_w)
    }

    /// Baseline `y` that vertically centres text (at `size`) within a band of
    /// `height` starting at `top` — **independent of the string's own glyphs**.
    ///
    /// For capitals-and-digits labels in a tight box (a stamp, a badge, a
    /// pill), prefer [`Painter::text_centred`] or [`Painter::mid_baseline`]:
    /// they centre the cap band rather than a line box with a tuned nudge, so
    /// they hold in every face.
    ///
    /// Centring on the *measured string* would drop caps-only labels (`Mint`)
    /// lower than descender labels (`tap`), since their glyph boxes differ. So
    /// we centre a fixed reference line with both a cap AND a descender (`"Ag"`)
    /// — every label then shares one baseline. The `+ size * OPTICAL_NUDGE`
    /// drops it a hair below the line-box centre (the eye expects descender
    /// space below the baseline); tune it if labels feel high (raise) or low
    /// (lower).
    pub fn centre_baseline(&self, top: f32, height: f32, size: f32) -> f32 {
        const OPTICAL_NUDGE: f32 = 0.10;
        let line = self.measure("Ag", size);
        top + height * 0.5 + line.offset_y - line.height * 0.5 + size * OPTICAL_NUDGE
    }

    // ── Vertical placement by cap height ────────────────────────────────────
    //
    // UI labels are mostly capitals and digits (`FILED 7/14`, `#13,358,880`,
    // `MEAN GAP`), and what the eye centres is their INK: the band from the
    // baseline up to the top of a capital. The point size is much taller than
    // that band (VT323's capitals are about half its size), and a line box
    // from ascender to descender hangs below it. Centre either of those in a
    // box and capitals sit visibly high, by a different amount per face.
    //
    // These place text by the cap band, so a label is centred in a stamp, on a
    // row's midline or beside an icon whatever the face, with no per-face
    // nudge. Descenders hang below the band, as they do in print.

    /// Height of a capital above the baseline in the proportional face.
    pub fn cap_height(&self, size: f32) -> f32 {
        self.measure("H", size).offset_y
    }

    /// Height of a capital above the baseline in the monospace face.
    pub fn cap_height_mono(&self, size: f32) -> f32 {
        self.measure_mono("H", size).offset_y
    }

    /// Height of a capital above the baseline in the body face.
    pub fn cap_height_body(&self, size: f32) -> f32 {
        self.cap_height_as(Face::Body, size)
    }

    /// Baseline that puts the middle of the capitals on `mid`.
    pub fn mid_baseline(&self, mid: f32, size: f32) -> f32 {
        mid + self.cap_height(size) * 0.5
    }

    /// [`Painter::mid_baseline`] for the body face.
    pub fn mid_baseline_body(&self, mid: f32, size: f32) -> f32 {
        mid + self.cap_height_body(size) * 0.5
    }

    /// [`Painter::mid_baseline`] for the monospace face.
    pub fn mid_baseline_mono(&self, mid: f32, size: f32) -> f32 {
        mid + self.cap_height_mono(size) * 0.5
    }

    /// Proportional text whose capitals are centred on `mid`: a row's
    /// midline, an icon's centre. Pair it with the icon's own centre and the
    /// two line up in any face.
    pub fn text_mid(&self, s: &str, x: f32, mid: f32, size: f32, color: Color) {
        self.text(s, x, self.mid_baseline(mid, size), size, color);
    }

    /// Monospace text whose capitals are centred on `mid`.
    pub fn mono_mid(&self, s: &str, x: f32, mid: f32, size: f32, color: Color) {
        self.mono(s, x, self.mid_baseline_mono(mid, size), size, color);
    }

    /// Body text whose capitals are centred on `mid`.
    pub fn body_mid(&self, s: &str, x: f32, mid: f32, size: f32, color: Color) {
        self.body(s, x, self.mid_baseline_body(mid, size), size, color);
    }

    /// Monospace text with the top of its capitals at `top`: the monospace
    /// twin of [`Painter::text_top`].
    pub fn mono_top(&self, s: &str, x: f32, top: f32, size: f32, color: Color) {
        let base = top + self.cap_height_mono(size);
        self.mono(s, x, base, size, color);
    }

    /// Proportional text centred in `rect` both ways, by its capitals: a
    /// stamp, a badge, a button's label.
    pub fn text_centred(&self, s: &str, rect: Rect, size: f32, color: Color) {
        let w = self.measure(s, size).width;
        let x = rect.x + (rect.w - w) * 0.5;
        self.text_mid(s, x, rect.y + rect.h * 0.5, size, color);
    }

    /// Monospace text centred in `rect` both ways, by its capitals.
    pub fn mono_centred(&self, s: &str, rect: Rect, size: f32, color: Color) {
        let w = self.measure_mono(s, size).width;
        let x = rect.x + (rect.w - w) * 0.5;
        self.mono_mid(s, x, rect.y + rect.h * 0.5, size, color);
    }

    /// Proportional text in `rect` with its capitals on the rect's midline,
    /// against its start, its centre or its end: a row's label, a figure
    /// right against a tile's edge, a chip's word. Inset `rect` for padding.
    ///
    /// The one call for "a label in a box". Placing it with
    /// [`Painter::text_top`] and an offset tuned by eye is how labels end up
    /// a point or two off centre, differently per face and per size.
    pub fn text_in(&self, s: &str, rect: Rect, size: f32, color: Color, align: Align) {
        let x = aligned_x(rect, self.measure(s, size).width, align);
        self.text_mid(s, x, rect.y + rect.h * 0.5, size, color);
    }

    /// [`Painter::text_in`] in the monospace face.
    pub fn mono_in(&self, s: &str, rect: Rect, size: f32, color: Color, align: Align) {
        let x = aligned_x(rect, self.measure_mono(s, size).width, align);
        self.mono_mid(s, x, rect.y + rect.h * 0.5, size, color);
    }

    /// Body text centred in `rect` both ways, by its capitals.
    pub fn body_centred(&self, s: &str, rect: Rect, size: f32, color: Color) {
        self.body_in(s, rect, size, color, Align::Center);
    }

    /// [`Painter::text_in`] in the body face: a caption under a figure, a
    /// row's secondary line, a sentence in a box.
    pub fn body_in(&self, s: &str, rect: Rect, size: f32, color: Color, align: Align) {
        let x = aligned_x(rect, self.measure_body(s, size).width, align);
        self.body_mid(s, x, rect.y + rect.h * 0.5, size, color);
    }

    /// Lines centred in `rect` as one block, each against `align`: a title
    /// over its subtitle in a list row, a figure over its caption in a tile.
    ///
    /// Placed by their capitals, `gap` apart (cap band to cap band), and the
    /// block's capitals are centred on the rect's midline, so a two-line row
    /// sits in its box the way a one-line label does. Descenders hang below
    /// their line, as in print; leave room for them in `gap`.
    ///
    /// `gap` is the caller's to choose, and the two uses want different numbers:
    /// a title over a subtitle is a visual gap (7 in an app bar's title box),
    /// while paragraph lines want the line advance minus a cap height, so their
    /// baselines land on the advance (`Message` passes 12 for a 12 pt detail's
    /// 22 pt advance). Nothing here infers leading from `line.size`.
    pub fn stack_in(&self, lines: &[Line<'_>], rect: Rect, align: Align, gap: f32) {
        let caps: Vec<f32> = lines
            .iter()
            .map(|l| self.cap_height_as(l.face, l.size))
            .collect();
        let block = caps.iter().sum::<f32>() + gap * lines.len().saturating_sub(1) as f32;
        let mut top = rect.y + (rect.h - block) * 0.5;
        for (line, cap) in lines.iter().zip(caps) {
            let w = self.measure_as(line.face, line.text, line.size).width;
            let x = aligned_x(rect, w, align);
            self.draw_as(line.face, line.text, x, top + cap, line.size, line.color);
            top += cap + gap;
        }
    }

    /// Did the user tap inside `rect` this frame? Asking marks `rect` as something to press:
    /// the mouse over it shows the pointer ([`crate::cursor`]).
    ///
    /// A "tap anywhere" check (skip an animation, dismiss on any tap) is not a button: read
    /// [`Painter::tap`] for it. A `rect` covering most of the screen is taken to be one and does
    /// not show the pointer, so one written with `tapped` cannot point the whole page (found
    /// 2026-11-15: a reveal's tap-to-skip over the screen did exactly that).
    ///
    /// It also offers `rect` to the page as a press ([`macroquad_text::dom::press`]): on the web
    /// a screen reader and the keyboard reach it as a button named by the text drawn on it.
    pub fn tapped(&self, rect: Rect) -> bool {
        let (mx, my) = mouse_position();
        let screen = screen_width() * screen_height();
        let anywhere = screen > 0.0 && rect.w * rect.h > screen * 0.5;
        if self.pressable && !anywhere {
            macroquad_text::dom::press(rect);
            if rect.contains(vec2(mx, my)) {
                crate::cursor::want_pointer();
            }
        }
        self.tap.is_some_and(|p| rect.contains(p))
    }

    /// Hover / pressed / clicked state for `rect` this frame (current-frame
    /// input only — no retained state). `enabled = false` reports all false.
    /// An enabled `rect` under the mouse shows the pointer ([`crate::cursor`]).
    pub fn interact(&self, rect: Rect, enabled: bool) -> Hit {
        if enabled && self.pressable {
            macroquad_text::dom::press(rect);
        }
        let (mx, my) = mouse_position();
        let over = enabled && rect.contains(vec2(mx, my));
        if over && self.pressable {
            crate::cursor::want_pointer();
        }
        let pressed = over && is_mouse_button_down(MouseButton::Left);
        Hit {
            hover: over && !pressed,
            pressed,
            clicked: enabled && self.tap.is_some_and(|t| rect.contains(t)),
        }
    }

    /// A default filled accent button — convenience wrapper over [`Button`].
    /// Returns true on a tap inside. For variants/accent see [`Button`].
    pub fn button(&self, label: &str, rect: Rect, enabled: bool) -> bool {
        crate::button::Button::new(label)
            .enabled(enabled)
            .show(self, rect)
    }

    /// A horizontal progress bar: `frac` (0..1) of `rect` filled with `fill`
    /// over the muted track (rounded).
    pub fn progress(&self, rect: Rect, frac: f32, fill: Color) {
        let r = rect.h * 0.5;
        draw_rounded_rect(
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            r,
            self.theme.color.bg_highlight,
        );
        let w = rect.w * frac.clamp(0.0, 1.0);
        if w > r {
            draw_rounded_rect(rect.x, rect.y, w, rect.h, r, fill);
        }
    }
}

/// One line of a [`Painter::stack_in`] block.
#[derive(Clone, Copy, Debug)]
pub struct Line<'s> {
    pub text: &'s str,
    pub size: f32,
    pub color: Color,
    /// The face it is set in: the proportional one unless [`Line::body`] or
    /// [`Line::mono`] said otherwise.
    pub face: Face,
    /// Whether [`Line::face`] is the monospace one. What this type carried
    /// before it had a body face; kept in step by [`Line::in_face`] so a host
    /// that reads it still builds, and never read by the painter.
    #[deprecated(note = "two faces became three: read `face` (`Face::Mono`) instead")]
    pub mono: bool,
}

impl<'s> Line<'s> {
    pub fn new(text: &'s str, size: f32, color: Color) -> Self {
        #[allow(deprecated)]
        Self {
            text,
            size,
            color,
            face: Face::Display,
            mono: false,
        }
    }

    /// The same line in `face`.
    pub fn in_face(self, face: Face) -> Self {
        #[allow(deprecated)]
        Self {
            face,
            mono: face == Face::Mono,
            ..self
        }
    }

    /// The same line in the monospace face.
    pub fn mono(self) -> Self {
        self.in_face(Face::Mono)
    }

    /// The same line in the body face: a subtitle under its title, a caption
    /// under its figure.
    pub fn body(self) -> Self {
        self.in_face(Face::Body)
    }
}

/// The breaking behind [`Painter::wrap`], given whether a line fits: words
/// joined while they fit, and a word too long for any line cut where it must
/// be. Apart from the painter so it is tested without a font.
fn wrap_words(text: &str, fits: impl Fn(&str) -> bool) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        let candidate = if line.is_empty() {
            word.to_string()
        } else {
            format!("{line} {word}")
        };
        if fits(&candidate) {
            line = candidate;
            continue;
        }
        if !line.is_empty() {
            lines.push(std::mem::take(&mut line));
        }
        for c in word.chars() {
            line.push(c);
            if !fits(&line) && line.chars().count() > 1 {
                line.pop();
                lines.push(std::mem::take(&mut line));
                line.push(c);
            }
        }
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

/// Where text `w` wide starts in `rect` for `align`.
fn aligned_x(rect: Rect, w: f32, align: Align) -> f32 {
    match align {
        Align::Start => rect.x,
        Align::Center => rect.x + (rect.w - w) * 0.5,
        Align::End => rect.right() - w,
    }
}

/// Filled rounded rectangle (macroquad has no high-level rounded rect).
///
/// A rounded rectangle in one quad, antialiased by a distance field.
///
/// The shader is the path: it is exact at any radius and its edge is smooth, so
/// a hairline ring reads as a line rather than as a staircase. A radius under
/// three quarters of a point is drawn as a plain rectangle instead — there is
/// no corner to antialias, and the rectangle joins the batch for nothing.
///
/// Where the shader cannot load (a backend without GLSL) this falls back to the
/// tessellated fan below, which is why it is still here: a surface with no GLSL
/// gets hard edges rather than nothing. The fan is a single convex polygon so
/// every pixel is drawn EXACTLY once; rects-plus-corner-discs double-draw the
/// overlaps, which is invisible for opaque fills and compounds alpha into dark
/// corner blobs for translucent ones.
pub fn draw_rounded_rect(x: f32, y: f32, w: f32, h: f32, r: f32, color: Color) {
    let r = r.min(w * 0.5).min(h * 0.5).max(0.0);
    if r < 0.75 {
        draw_rectangle(x, y, w, h, color);
        return;
    }
    if crate::sdf::fill(Rect::new(x, y, w, h), r, color) {
        return;
    }
    use std::f32::consts::PI;
    const SEG: usize = 4;
    let corners = [
        (x + r, y + r, PI, 1.5 * PI),           // top-left
        (x + w - r, y + r, 1.5 * PI, 2.0 * PI), // top-right
        (x + w - r, y + h - r, 0.0, 0.5 * PI),  // bottom-right
        (x + r, y + h - r, 0.5 * PI, PI),       // bottom-left
    ];
    let mut pts: Vec<Vec2> = Vec::with_capacity(4 * (SEG + 1));
    for (cx, cy, a0, a1) in corners {
        for i in 0..=SEG {
            let t = a0 + (a1 - a0) * (i as f32 / SEG as f32);
            pts.push(vec2(cx + r * t.cos(), cy + r * t.sin()));
        }
    }
    let centre = vec2(x + w * 0.5, y + h * 0.5);
    for i in 0..pts.len() {
        draw_triangle(centre, pts[i], pts[(i + 1) % pts.len()], color);
    }
}

// Re-export the colour ops widgets commonly need alongside the Painter.
pub use theme::{shade, with_alpha};

/// A tap this frame — a fresh touch (mobile) OR a mouse press (desktop). Touch
/// is checked first so wallet-webview runs exercise the real touch path.
///
/// # Deprecated: fires on touch-*down*
///
/// This reports a tap the instant a finger lands, so a finger that touches a
/// control and slides away still activates it — not how a native control
/// behaves, and on a mint button the difference between a mis-tap the buyer
/// can take back and one they can't. It also makes swipe impossible: a drag
/// across a grid would select whatever it started on *and* scroll.
///
/// [`crate::Gestures`] resolves a tap on release, within a small slop, and
/// recognises swipes as mutually exclusive with taps. Hold one on your app
/// state, call `update()` once per frame, and pass `.tap` here instead:
///
/// ```ignore
/// let gesture = self.gestures.update();
/// let p = Painter::new(font, mono, theme, gesture.tap);
/// ```
///
/// Kept (rather than removed) so any out-of-tree caller gets a warning and
/// this explanation instead of a broken build.
#[deprecated(
    note = "fires on touch-down, so dragging off a control still activates it; use `Gestures` and pass `Gesture::tap`"
)]
pub fn frame_tap() -> Option<Vec2> {
    for t in crate::gesture::touch_points() {
        if matches!(t.phase, TouchPhase::Started) {
            return Some(t.position);
        }
    }
    if is_mouse_button_pressed(MouseButton::Left) {
        let (x, y) = mouse_position();
        return Some(vec2(x, y));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::wrap_words;

    /// A line fits when it has at most `n` characters: a monospace measure.
    fn width(n: usize) -> impl Fn(&str) -> bool {
        move |s: &str| s.chars().count() <= n
    }

    #[test]
    fn words_wrap_at_spaces() {
        assert_eq!(
            wrap_words("the quick brown fox jumps", width(10)),
            ["the quick", "brown fox", "jumps"]
        );
    }

    #[test]
    fn a_word_wider_than_a_line_is_cut_where_it_must_be() {
        assert_eq!(
            wrap_words("see stake1u8a9bcdefg now", width(6)),
            ["see", "stake1", "u8a9bc", "defg", "now"]
        );
    }

    #[test]
    fn nothing_wraps_to_no_lines() {
        assert!(wrap_words("   ", width(10)).is_empty());
        assert_eq!(
            wrap_words("one", width(0)),
            ["o", "n", "e"],
            "never an empty line"
        );
    }
}
