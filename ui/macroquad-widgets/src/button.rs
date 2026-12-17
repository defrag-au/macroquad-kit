//! `Button` atom — a rounded, accent button with idle / hover / pressed /
//! disabled states and four weights (filled / tonal / outline / ghost).
//!
//! Stateless per the crate charter: hover and pressed are derived purely from
//! *this frame's* input (via [`Painter::interact`]), and "clicked" rides the
//! host's tap. The accent defaults to the active theme's, overridable per call.
//!
//! **A row of buttons reads by weight.** One `Filled` press is the thing to
//! do; `Outline` is the other thing a reader may do; `Ghost` is the way out
//! or the destructive aside. `Tonal` is for knobs — a stepper's `−`/`+`, a
//! toggle — more than for a row's second action, where its wash reads as a
//! disabled `Filled`.
//!
//! **The label always fits.** A label wider than its button steps down to
//! [`MIN_LABEL_SCALE`] of its size, and is cut with an ellipsis only if it
//! still does not fit, so a price in a label ("Move to 0.0255 WETH") never
//! runs out of the press. A host that wants the button as wide as its label
//! asks [`Button::natural_width`].

use macroquad::prelude::*;
use ui_theme::{Ink, TextSize, Token};

use crate::painter::{Painter, draw_rounded_rect, shade, with_alpha};
use crate::shape::stroke_rounded;

/// The least a label is scaled to before it is cut instead.
pub const MIN_LABEL_SCALE: f32 = 0.8;

/// Visual weight.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonVariant {
    /// Solid accent fill, dark label — primary CTA.
    Filled,
    /// Translucent accent fill, accent label — secondary / knobs.
    Tonal,
    /// A hairline in the accent, accent label — a row's second action.
    Outline,
    /// Fill only on hover/press, accent label — quiet / inline.
    Ghost,
}

/// The button's corner.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ButtonShape {
    /// A soft rectangle: the default, and what a wide or tall press wants.
    #[default]
    Soft,
    /// Fully rounded ends, as a chip's: for a row of compact presses beside
    /// chips and pills.
    Pill,
}

impl ButtonShape {
    fn radius(self, rect: Rect) -> f32 {
        match self {
            ButtonShape::Soft => (rect.h * 0.22).min(10.0),
            ButtonShape::Pill => rect.h * 0.5,
        }
    }

    /// The room a button `height` tall wants on each side of its label.
    fn side(self, height: f32) -> f32 {
        match self {
            ButtonShape::Soft => (height * 0.3).min(12.0),
            ButtonShape::Pill => (height * 0.4).min(16.0),
        }
    }

    /// The room kept clear on each side of the label in `rect`: a square
    /// press (a stepper's `+`) keeps its glyph whole.
    fn pad(self, rect: Rect) -> f32 {
        self.side(rect.h).min(rect.w * 0.15)
    }
}

pub struct Button<'a> {
    label: &'a str,
    variant: ButtonVariant,
    /// Which ink the fill takes. [`Ink`] rather than `Option<Color>` on
    /// purpose: `None` says *absent*, but a themed default is the opposite of
    /// absent — it is the considered answer, and naming it here means reading
    /// this struct tells you what the button will look like.
    accent: Ink<Color>,
    enabled: bool,
    shape: ButtonShape,
    /// The label's step on the type ramp. Resolved in [`Self::show`], where a
    /// `Painter` (and so a theme) finally exists.
    size: ButtonTextSize,
}

/// A button's label size: a ramp step, or a raw height for the callers that
/// genuinely size their glyph from their own geometry.
#[derive(Clone, Copy)]
enum ButtonTextSize {
    Step(TextSize),
    /// theme-exempt: a glyph scaled to the control's own height — see
    /// `quantity_stepper`, whose `−`/`+` must grow with the row.
    Px(f32),
}

impl<'a> Button<'a> {
    pub fn new(label: &'a str) -> Self {
        Self {
            label,
            variant: ButtonVariant::Filled,
            accent: Ink::Token(Token::Accent),
            enabled: true,
            shape: ButtonShape::Soft,
            size: ButtonTextSize::Step(TextSize::Xl2),
        }
    }

    pub fn variant(mut self, variant: ButtonVariant) -> Self {
        self.variant = variant;
        self
    }

    pub fn shape(mut self, shape: ButtonShape) -> Self {
        self.shape = shape;
        self
    }

    /// The label's size on `p`'s ramp, before any fitting.
    fn label_size(&self, p: &Painter) -> f32 {
        match self.size {
            ButtonTextSize::Step(step) => p.size(step),
            ButtonTextSize::Px(px) => px,
        }
    }

    /// How wide a button `height` tall is when it is sized to its label: the
    /// label at full size, and the shape's room on each side.
    pub fn natural_width(&self, p: &Painter, height: f32) -> f32 {
        let side = self.shape.side(height);
        (p.measure(self.label, self.label_size(p)).width + side * 2.0).ceil()
    }

    /// Override the fill ink — a token, a wash, or a fixed colour.
    ///
    /// `impl Into<Ink<Color>>`, so `.accent(some_color)` and
    /// `.accent(Token::Success)` both still read naturally.
    pub fn accent(mut self, accent: impl Into<Ink<Color>>) -> Self {
        self.accent = accent.into();
        self
    }

    /// Size the label from the type ramp.
    pub fn text_size(mut self, size: TextSize) -> Self {
        self.size = ButtonTextSize::Step(size);
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Size the label in raw pixels.
    ///
    /// For a glyph whose size is a proportion of the control's own geometry,
    /// not a step on the type ramp — `quantity_stepper` sizes its `−`/`+` from
    /// the row height so the whole control scales together. Prefer
    /// [`Self::text_size`] everywhere else.
    pub fn font_size(mut self, font_size: f32) -> Self {
        self.size = ButtonTextSize::Px(font_size);
        self
    }

    /// Draw into `rect`; returns true if tapped/clicked this frame.
    pub fn show(&self, p: &Painter, rect: Rect) -> bool {
        let hit = p.interact(rect, self.enabled);
        let a = self.accent.resolve(&p.theme);
        let muted = p.theme.color.text_muted;

        let (fill, label_col) = match self.variant {
            ButtonVariant::Filled => {
                let f = if !self.enabled {
                    p.theme.color.bg_highlight
                } else if hit.pressed {
                    shade(a, 0.82)
                } else if hit.hover {
                    shade(a, 1.12)
                } else {
                    a
                };
                (
                    f,
                    if self.enabled {
                        p.theme.color.bg_primary
                    } else {
                        muted
                    },
                )
            }
            ButtonVariant::Tonal => {
                let f = if !self.enabled {
                    with_alpha(muted, 0.10)
                } else if hit.pressed {
                    with_alpha(a, 0.32)
                } else if hit.hover {
                    with_alpha(a, 0.22)
                } else {
                    with_alpha(a, 0.13)
                };
                (f, if self.enabled { a } else { muted })
            }
            ButtonVariant::Outline | ButtonVariant::Ghost => {
                let f = if !self.enabled {
                    with_alpha(a, 0.0)
                } else if hit.pressed {
                    with_alpha(a, 0.22)
                } else if hit.hover {
                    with_alpha(a, 0.12)
                } else {
                    with_alpha(a, 0.0)
                };
                (f, if self.enabled { a } else { muted })
            }
        };

        let radius = self.shape.radius(rect);
        draw_rounded_rect(rect.x, rect.y, rect.w, rect.h, radius, fill);
        if self.variant == ButtonVariant::Outline {
            let edge = match (self.enabled, hit.hover || hit.pressed) {
                (false, _) => with_alpha(muted, 0.35),
                (true, true) => a,
                (true, false) => with_alpha(a, 0.55),
            };
            stroke_rounded(rect, radius, 1.0, edge);
        }

        let room = (rect.w - self.shape.pad(rect) * 2.0).max(0.0);
        let (label, size) = fitted(p, self.label, self.label_size(p), room);

        // Pressed nudges the label down a hair — tactile "push in".
        let nudge = if hit.pressed { 1.0 } else { 0.0 };
        let dim = p.measure(&label, size);
        let baseline = p.centre_baseline(rect.y, rect.h, size) + nudge;
        p.text(
            &label,
            rect.x + (rect.w - dim.width) * 0.5,
            baseline,
            size,
            label_col,
        );

        hit.clicked
    }
}

/// `label` as it is drawn in `room` points: at `size` when it fits, stepped
/// down as far as [`MIN_LABEL_SCALE`] when that makes it fit, and cut with an
/// ellipsis at that smallest size otherwise.
fn fitted(p: &Painter, label: &str, size: f32, room: f32) -> (String, f32) {
    let scale = label_scale(p.measure(label, size).width, room);
    let size = size * scale;
    match p.measure(label, size).width <= room {
        true => (label.to_owned(), size),
        false => (p.fit(label, size, room), size),
    }
}

/// How far a label `width` wide is scaled to sit in `room`: 1 when it fits,
/// never under [`MIN_LABEL_SCALE`].
fn label_scale(width: f32, room: f32) -> f32 {
    match width > room && width > 0.0 {
        true => (room / width).clamp(MIN_LABEL_SCALE, 1.0),
        false => 1.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_label_that_fits_keeps_its_size() {
        assert_eq!(label_scale(80.0, 100.0), 1.0);
        assert_eq!(label_scale(100.0, 100.0), 1.0);
        assert_eq!(label_scale(0.0, 0.0), 1.0);
    }

    #[test]
    fn a_label_a_little_too_wide_steps_down_to_fit() {
        let scale = label_scale(110.0, 100.0);
        assert!(scale < 1.0 && scale > MIN_LABEL_SCALE);
        assert!(110.0 * scale <= 100.0 + f32::EPSILON * 110.0);
    }

    #[test]
    fn a_label_far_too_wide_stops_at_the_floor_and_is_cut_there() {
        assert_eq!(label_scale(400.0, 100.0), MIN_LABEL_SCALE);
    }

    #[test]
    fn a_pill_is_fully_rounded_and_a_soft_corner_is_capped() {
        let r = Rect::new(0.0, 0.0, 120.0, 36.0);
        assert_eq!(ButtonShape::Pill.radius(r), 18.0);
        assert!(ButtonShape::Soft.radius(Rect::new(0.0, 0.0, 300.0, 80.0)) <= 10.0);
    }

    #[test]
    fn a_square_press_keeps_room_for_its_glyph() {
        let r = Rect::new(0.0, 0.0, 28.0, 28.0);
        for shape in [ButtonShape::Soft, ButtonShape::Pill] {
            assert!(r.w - shape.pad(r) * 2.0 >= r.w * 0.7 - 0.001);
        }
    }
}
