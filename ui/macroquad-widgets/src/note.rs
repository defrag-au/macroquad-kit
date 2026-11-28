//! `Note` — a small panel floating beside what it is about: a few lines sized
//! to their text, over the anchor and centred on it, under it where there is
//! no room above, and never off the page.
//!
//! What a tooltip is on a desk and what a tapped figure opens on a phone: a
//! price's breakdown over its tag, a holder's name over their cell, a rule
//! over the control it governs. Two calls, so the host can use the rect
//! between them (hit-test it, keep the pointer's tip open while it is over
//! the note):
//!
//! ```ignore
//! let lines = [
//!     Line::new("Floor 412 ADA", p.size(TextSize::Sm), c.text_primary),
//!     Line::new("3 listed under it", p.size(TextSize::Xs), c.text_muted).body(),
//! ];
//! let r = note_rect(p, tag, body, &lines, 0.0);
//! note(p, r, &lines, NoteShadow::Offset);
//! ```
//!
//! **A caller's button.** `extra` points of room are left under the lines,
//! and [`note`] returns the rect of that room: draw a button there and the
//! note is a small dialog (`Copy`, `Open`). A note with room is at least
//! [`NOTE_ACTION_W`] wide, so a short line does not leave a button no
//! thumb can hit.
//!
//! **The shadow is the caller's.** This crate has no blur — the soft shadow
//! is `macroquad-gamekit`'s `Lighting`, and the gamekit depends on this crate,
//! not the other way round. So [`NoteShadow::Offset`] is a plain dark panel a
//! few points down, which needs nothing, and [`NoteShadow::Cast`] hands the
//! note's rect and corner to whatever the host lights with (`macroquad-app`'s
//! `AppLight::shadow`).
//!
//! **Each line is fitted, with a unit to spare.** A line longer than the page
//! allows is cut with an ellipsis rather than run out of the panel. The room
//! it is fitted to is the panel's width less its padding *plus one*: the
//! panel was sized from the widest line, and taking the padding off again
//! lands a rounding error short of it, which cut the widest line of every
//! note by one letter before the slack was there.
//!
//! Stateless: where the note is and whether it shows are the host's. Moved
//! here from the holder app once a second screen wanted one.

use macroquad::prelude::*;

use crate::painter::{Face, Line, Painter};
use crate::shape::{fill_rounded, stroke_rounded};
use crate::theme::with_alpha;

/// Between a note and what it is about.
pub const NOTE_GAP: f32 = 4.0;
/// A note's corner.
pub const NOTE_R: f32 = 10.0;
/// The least width of the text column in a note that leaves room for a
/// caller's button: narrower than this and the button is no target.
pub const NOTE_ACTION_W: f32 = 150.0;

/// Inside the panel, on every side.
const PAD: f32 = 12.0;
/// Between one line's box and the next.
const LINE_GAP: f32 = 5.0;
/// The least a note keeps from the sides of its bounds, and from their top
/// and bottom.
const SIDE: f32 = 8.0;
const EDGE: f32 = 4.0;

/// One line of a note that owns its text: what a host builds and keeps (a
/// formatted price, a name read from a reply) before the note borrows it.
#[derive(Clone, Debug)]
pub struct NoteLine {
    pub text: String,
    pub size: f32,
    pub color: Color,
    pub face: Face,
}

impl NoteLine {
    /// A line in the proportional face.
    pub fn new(text: impl Into<String>, size: f32, color: Color) -> Self {
        Self {
            text: text.into(),
            size,
            color,
            face: Face::Display,
        }
    }

    /// The same line in `face`.
    pub fn in_face(self, face: Face) -> Self {
        Self { face, ..self }
    }

    /// The same line in the body face.
    pub fn body(self) -> Self {
        self.in_face(Face::Body)
    }

    /// The same line in the monospace face.
    pub fn mono(self) -> Self {
        self.in_face(Face::Mono)
    }

    /// The line as [`note`] and [`Painter::stack_in`] take it.
    pub fn line(&self) -> Line<'_> {
        Line::new(&self.text, self.size, self.color).in_face(self.face)
    }
}

/// [`NoteLine`]s as the lines a note draws.
pub fn note_lines(lines: &[NoteLine]) -> Vec<Line<'_>> {
    lines.iter().map(NoteLine::line).collect()
}

/// What lifts a note off the page under it.
#[derive(Clone, Copy, Default)]
pub enum NoteShadow<'a> {
    /// A dark panel a few points down: no shader, no blur, nothing to own.
    #[default]
    Offset,
    /// The host's own: called with the note's rect and its corner radius,
    /// before the panel is filled. For a soft shadow from the gamekit's
    /// `Lighting` (`|r, radius| light.shadow(r, radius, 10.0)`).
    Cast(&'a dyn Fn(Rect, f32)),
    /// None: a note over a ground already darker than any shadow.
    Flat,
}

impl NoteShadow<'_> {
    fn draw(&self, r: Rect) {
        match self {
            Self::Offset => {
                // Two steps rather than one, so the edge is not a hard line.
                fill_rounded(
                    Rect::new(r.x - 1.0, r.y + 2.0, r.w + 2.0, r.h + 3.0),
                    NOTE_R + 1.0,
                    with_alpha(BLACK, 0.22),
                );
                fill_rounded(
                    Rect::new(r.x, r.y + 2.0, r.w, r.h + 1.0),
                    NOTE_R,
                    with_alpha(BLACK, 0.3),
                );
            }
            Self::Cast(cast) => cast(r, NOTE_R),
            Self::Flat => {}
        }
    }
}

/// Where a note saying `lines` goes: over `anchor` and centred on it, under
/// it when there is no room above, and inside `bounds` either way. `extra` is
/// room left under the lines for whatever the caller adds (a button).
///
/// Wider than `bounds` allows, it is as wide as they allow and [`note`] cuts
/// the lines to fit. Taller, it keeps to the top of `bounds`.
pub fn note_rect(p: &Painter, anchor: Rect, bounds: Rect, lines: &[Line], extra: f32) -> Rect {
    let (w, h) = geometry(
        lines
            .iter()
            .map(|l| (p.measure_as(l.face, l.text, l.size).width, l.size)),
        extra,
    );
    place(vec2(w, h), anchor, bounds)
}

/// A note's size from each line's `(width, point size)`. Apart from the
/// painter, as [`place`] is, so both are tested without a font.
fn geometry(lines: impl Iterator<Item = (f32, f32)>, extra: f32) -> (f32, f32) {
    let (mut widest, mut text_h, mut n) = (0.0f32, 0.0, 0);
    for (w, size) in lines {
        widest = widest.max(w);
        text_h += size;
        n += 1;
    }
    let floor = if extra > 0.0 { NOTE_ACTION_W } else { 0.0 };
    let gaps = LINE_GAP * (n as f32 - 1.0).max(0.0);
    (
        widest.max(floor) + PAD * 2.0,
        text_h + gaps + PAD * 2.0 + extra.max(0.0),
    )
}

/// A note of `size` beside `anchor`, inside `bounds`.
fn place(size: Vec2, anchor: Rect, bounds: Rect) -> Rect {
    let w = size.x.min(bounds.w - SIDE * 2.0).max(0.0);
    let h = size.y;
    // `min` then `max` rather than `clamp`: bounds narrower than the margins
    // would make the low edge the higher one, and `clamp` panics on that.
    let x = (anchor.center().x - w * 0.5)
        .min(bounds.right() - SIDE - w)
        .max(bounds.x + SIDE);
    let above = anchor.y - NOTE_GAP - h;
    let y = if above >= bounds.y + EDGE {
        above
    } else {
        (anchor.bottom() + NOTE_GAP)
            .min(bounds.bottom() - h - EDGE)
            .max(bounds.y + EDGE)
    };
    Rect::new(x, y, w, h)
}

/// Draw a note in `r` (from [`note_rect`]): a raised panel with `lines` down
/// its left. Returns the room left under them, which is empty unless
/// `note_rect` was asked for some.
///
/// The panel covers what is under it ([`macroquad_text::dom::cover`]), so a
/// capture's report and a page drawing the text itself both know the words
/// behind it are hidden.
pub fn note(p: &Painter, r: Rect, lines: &[Line], shadow: NoteShadow) -> Rect {
    let c = p.theme.color;
    shadow.draw(r);
    macroquad_text::dom::cover(r, 1.0);
    fill_rounded(r, NOTE_R, c.bg_highlight);
    stroke_rounded(r, NOTE_R, 1.0, with_alpha(c.text_muted, 0.5));
    let x = r.x + PAD;
    let mut y = r.y + PAD;
    // A unit over the room: see the module docs.
    let room = r.w - PAD * 2.0 + 1.0;
    for l in lines {
        let text = p.fit_as(l.face, l.text, l.size, room);
        match l.face {
            Face::Display => p.text_top(&text, x, y, l.size, l.color),
            Face::Body => p.body_top(&text, x, y, l.size, l.color),
            Face::Mono => p.mono_top(&text, x, y, l.size, l.color),
        }
        y += l.size + LINE_GAP;
    }
    Rect::new(x, y, r.w - PAD * 2.0, (r.bottom() - PAD - y).max(0.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOUNDS: Rect = Rect {
        x: 0.0,
        y: 0.0,
        w: 400.0,
        h: 600.0,
    };

    #[test]
    fn a_note_is_as_wide_as_its_widest_line_and_as_tall_as_them_all() {
        let (w, h) = geometry([(80.0, 13.0), (120.0, 11.0)].into_iter(), 0.0);
        assert_eq!(w, 120.0 + PAD * 2.0);
        assert_eq!(h, 13.0 + LINE_GAP + 11.0 + PAD * 2.0);
    }

    #[test]
    fn room_for_a_button_widens_a_short_note_and_adds_its_height() {
        let (w, h) = geometry([(40.0, 13.0)].into_iter(), 36.0);
        assert_eq!(w, NOTE_ACTION_W + PAD * 2.0);
        assert_eq!(h, 13.0 + PAD * 2.0 + 36.0);
    }

    #[test]
    fn no_lines_is_only_the_padding() {
        assert_eq!(geometry(std::iter::empty(), 0.0), (PAD * 2.0, PAD * 2.0));
    }

    #[test]
    fn it_sits_over_its_anchor_and_centred_on_it() {
        let anchor = Rect::new(180.0, 300.0, 40.0, 20.0);
        let r = place(vec2(100.0, 50.0), anchor, BOUNDS);
        assert_eq!(r, Rect::new(150.0, 300.0 - NOTE_GAP - 50.0, 100.0, 50.0));
    }

    #[test]
    fn with_no_room_above_it_goes_under() {
        let anchor = Rect::new(180.0, 20.0, 40.0, 20.0);
        let r = place(vec2(100.0, 50.0), anchor, BOUNDS);
        assert_eq!(r.y, anchor.bottom() + NOTE_GAP);
    }

    #[test]
    fn it_is_kept_inside_the_bounds_at_either_side() {
        let left = place(vec2(100.0, 50.0), Rect::new(0.0, 300.0, 20.0, 20.0), BOUNDS);
        assert_eq!(left.x, SIDE);
        let right = place(
            vec2(100.0, 50.0),
            Rect::new(390.0, 300.0, 10.0, 20.0),
            BOUNDS,
        );
        assert_eq!(right.right(), BOUNDS.right() - SIDE);
    }

    #[test]
    fn wider_than_the_bounds_it_is_as_wide_as_they_allow() {
        let r = place(
            vec2(900.0, 50.0),
            Rect::new(180.0, 300.0, 40.0, 20.0),
            BOUNDS,
        );
        assert_eq!((r.x, r.w), (SIDE, BOUNDS.w - SIDE * 2.0));
    }

    #[test]
    fn bounds_narrower_than_the_margins_do_not_panic() {
        let narrow = Rect::new(0.0, 0.0, 10.0, 600.0);
        let r = place(vec2(100.0, 50.0), Rect::new(2.0, 300.0, 4.0, 4.0), narrow);
        assert_eq!(r.w, 0.0);
    }

    #[test]
    fn under_an_anchor_at_the_foot_it_stays_above_the_bottom_edge() {
        // No room above (taller than the space over the anchor), and under it
        // would run off: it is held at the bottom edge instead.
        let anchor = Rect::new(180.0, 100.0, 40.0, 480.0);
        let r = place(vec2(100.0, 200.0), anchor, BOUNDS);
        assert_eq!(r.bottom(), BOUNDS.bottom() - EDGE);
    }

    #[test]
    fn an_owned_line_keeps_its_face() {
        let l = NoteLine::new("0x3f", 11.0, WHITE).mono();
        assert_eq!(l.line().face, Face::Mono);
        assert_eq!(
            NoteLine::new("why", 11.0, WHITE).body().line().face,
            Face::Body
        );
    }
}
