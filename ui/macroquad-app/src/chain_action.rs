//! `ChainAction` — one line saying what just happened on a chain, with the
//! hash that names it and a press that copies the hash whole.
//!
//! "Offer placed · 0x4f2a…91c3 · Copy". For a transaction that was sent, an
//! order that was posted, a cancel that went through: anything a reader may
//! want to look up afterwards, or paste to someone who asks "which one?". The
//! hash is shown shortened, since nobody reads the middle of one, and the copy
//! is always the whole of it.
//!
//! It is a [`Callout`](macroquad_widgets::callout) with a subject: the tone
//! says how it went ([`CalloutTone::Busy`] while it is on its way,
//! `Positive` once it landed, `Negative` when the chain refused it), drawn as
//! a tinted band so it reads as a notice rather than as a line of the form it
//! sits in. It lives here rather than in `macroquad-widgets` because its copy
//! is a [`CopyButton`], which the page takes the tap for.
//!
//! ```ignore
//! // once, beside the state it reports on
//! let mut notice = ChainAction::new();
//! // every frame there is something to say, between keyboard.begin() and .end()
//! let vm = ChainActionVm { tone: CalloutTone::Positive, text: "Offer placed", hash: &hash };
//! notice.show(p, &mut keyboard, rect, &vm, PagePress::Laid);
//! ```
//!
//! **The text gives way, the hash does not.** In a narrow rect the sentence is
//! cut first; the short hash and the copy press are always whole, because
//! they are what the notice is for. With no room even for those, the hash is
//! dropped and the press stays: the copy still works.

use macroquad::prelude::{Color, Rect};
use macroquad_widgets::{
    Align, CalloutTone, Painter, draw_circle, fill_rounded, stroke_rounded, theme::with_alpha,
    tone_ink,
};
use ui_theme::TextSize;

use crate::Keyboard;
use crate::glyph::{Glyph, draw_glyph};
use crate::page_button::{CopyButton, CopyOutcome};

/// The notice's height, in points.
pub const CHAIN_ACTION_H: f32 = 36.0;

/// How many characters of a hash are kept at its start (after any `0x`) and
/// at its end.
const KEEP: (usize, usize) = (6, 4);
/// Inside the band, at each end.
const PAD: f32 = 12.0;
/// Between the band's parts.
const GAP: f32 = 10.0;
/// The copy press: a glyph and a word.
const COPY_H: f32 = 26.0;

/// Whether the copy press may lay its page element this frame.
///
/// A page button is a real element over the canvas, so it must not be laid
/// while something is drawn over the notice (a menu, a sheet) or while the
/// notice is scrolled half out of its body: the element would take taps meant
/// for what covers it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PagePress {
    /// The notice is whole and on top: the press works.
    Laid,
    /// Something covers it, or it is partly out of view: draw it, inert.
    Covered,
}

/// What the notice says.
#[derive(Clone, Copy, Debug)]
pub struct ChainActionVm<'a> {
    pub tone: CalloutTone,
    /// What happened: "Offer placed", "Sent", "Cancelled".
    pub text: &'a str,
    /// The transaction or order hash, whole. Shown shortened, copied whole.
    pub hash: &'a str,
}

/// See the [module docs](self).
#[derive(Clone)]
pub struct ChainAction {
    copy: CopyButton,
}

impl Default for ChainAction {
    fn default() -> Self {
        Self::new()
    }
}

impl ChainAction {
    pub fn new() -> Self {
        Self {
            copy: CopyButton::new("Copy").labels("Copied", "Blocked"),
        }
    }

    /// Draw `vm` as a band across `rect` (made for [`CHAIN_ACTION_H`]).
    /// Returns what the browser did with a copy this frame, if anything.
    pub fn show(
        &mut self,
        p: &Painter,
        keyboard: &mut Keyboard,
        rect: Rect,
        vm: &ChainActionVm,
        press: PagePress,
    ) -> Option<CopyOutcome> {
        let c = p.theme.color;
        let tone = tone_ink(&p.theme, vm.tone);
        let now = p.time();
        let radius = (rect.h * 0.28).min(10.0);
        fill_rounded(rect, radius, with_alpha(tone, 0.10));
        stroke_rounded(rect, radius, 1.0, with_alpha(tone, 0.35));

        let mid = rect.center().y;
        let text_size = p.size(TextSize::Sm);
        let hash_size = p.size(TextSize::Xs);
        let short = short_hash(vm.hash);

        // The press, at the end: sized for its widest face so it does not
        // jump when it says "Copied".
        let copy_w = ["Copy", "Copied", "Blocked"]
            .iter()
            .map(|face| p.measure(face, hash_size).width)
            .fold(0.0, f32::max)
            + 34.0;
        let copy_r = Rect::new(
            rect.right() - PAD * 0.5 - copy_w,
            mid - COPY_H * 0.5,
            copy_w,
            COPY_H,
        );

        // A tick once it is done; a dot while it is anything else.
        let mark = Rect::new(rect.x + PAD, mid - 7.0, 14.0, 14.0);
        match vm.tone {
            CalloutTone::Positive => draw_glyph(Glyph::Check, mark, tone),
            _ => draw_circle(mark.center().x, mid, 3.5, tone),
        }

        let left = mark.right() + 8.0;
        let room = (copy_r.x - GAP - left).max(0.0);
        let hash_w = p.measure_mono(&short, hash_size).width;
        // The hash is whole or absent; the sentence takes what is left.
        let shows_hash = !short.is_empty() && hash_w <= room;
        let text_room = match shows_hash {
            true => (room - hash_w - GAP).max(0.0),
            false => room,
        };
        let text = p.fit(vm.text, text_size, text_room);
        p.text_mid(&text, left, mid, text_size, tone);
        if shows_hash {
            let text_w = match text.is_empty() {
                true => 0.0,
                false => p.measure(&text, text_size).width + GAP,
            };
            p.mono_mid(&short, left + text_w, mid, hash_size, c.text_secondary);
        }

        let copied = self.copy.said(now) == Some(CopyOutcome::Copied);
        match press {
            PagePress::Laid => {
                self.copy
                    .show_with(p, keyboard, copy_r, vm.hash, now, |p, r, face| {
                        copy_face(p, r, face, tone, copied)
                    })
            }
            PagePress::Covered => {
                copy_face(&p.untapped(), copy_r, self.copy.face(now), tone, copied);
                None
            }
        }
    }
}

/// The copy press's face: a small pill in the notice's own ink, a tick in
/// place of the copy glyph once it copied. Returns whether the canvas saw it
/// pressed (only ever true natively; the page's element takes the tap on the
/// web).
fn copy_face(p: &Painter, r: Rect, face: &str, tone: Color, copied: bool) -> bool {
    let hit = p.interact(r, true);
    let wash = match (copied, hit.pressed, hit.hover) {
        (true, ..) => 0.24,
        (false, true, _) => 0.30,
        (false, false, true) => 0.22,
        (false, false, false) => 0.14,
    };
    fill_rounded(r, r.h * 0.5, with_alpha(tone, wash));
    let glyph = match copied {
        true => Glyph::Check,
        false => Glyph::Copy,
    };
    draw_glyph(
        glyph,
        Rect::new(r.x + 9.0, r.center().y - 6.5, 13.0, 13.0),
        tone,
    );
    let size = p.size(TextSize::Xs);
    let label = Rect::new(r.x + 26.0, r.y, r.w - 34.0, r.h);
    p.text_in(face, label, size, tone, Align::Start);
    hit.clicked
}

/// A hash as it is shown: its first six and last four characters around an
/// ellipsis, keeping a leading `0x`. One short enough to read is left whole,
/// and surrounding space is not part of it.
///
/// ```
/// # use macroquad_app::short_hash;
/// assert_eq!(
///     short_hash("0x4f2a9c1e77b0d3a8c6e5f4a3b2c1d0e9f8a7b6c5d4e3f2a1b0c9d8e7f6a591c3"),
///     "0x4f2a9c…91c3"
/// );
/// assert_eq!(short_hash("0xabc123"), "0xabc123");
/// ```
pub fn short_hash(hash: &str) -> String {
    let hash = hash.trim();
    let (prefix, body) = match hash.get(..2) {
        Some(p) if p.eq_ignore_ascii_case("0x") => (&hash[..2], &hash[2..]),
        _ => ("", hash),
    };
    let chars: Vec<char> = body.chars().collect();
    // Cutting must save something: the ellipsis is a character too.
    if chars.len() <= KEEP.0 + KEEP.1 + 1 {
        return hash.to_owned();
    }
    let head: String = chars[..KEEP.0].iter().collect();
    let tail: String = chars[chars.len() - KEEP.1..].iter().collect();
    format!("{prefix}{head}…{tail}")
}

#[cfg(test)]
mod tests {
    use super::*;

    const HASH: &str = "0x4f2a9c1e77b0d3a8c6e5f4a3b2c1d0e9f8a7b6c5d4e3f2a1b0c9d8e7f6a591c3";

    #[test]
    fn a_hash_keeps_its_prefix_its_start_and_its_end() {
        assert_eq!(short_hash(HASH), "0x4f2a9c…91c3");
    }

    #[test]
    fn a_hash_without_a_prefix_is_cut_the_same_way() {
        // A Cardano transaction id has no `0x`.
        assert_eq!(short_hash(&HASH[2..]), "4f2a9c…91c3");
    }

    #[test]
    fn the_prefix_is_kept_as_it_was_written() {
        assert_eq!(short_hash(&HASH.replacen("0x", "0X", 1)), "0X4f2a9c…91c3");
    }

    #[test]
    fn a_short_one_is_left_whole() {
        assert_eq!(short_hash("0xabc123"), "0xabc123");
        // Eleven characters: cutting would put ten and an ellipsis in their place.
        assert_eq!(short_hash("0x0123456789a"), "0x0123456789a");
        assert_eq!(short_hash("0x0123456789ab"), "0x012345…89ab");
        assert_eq!(short_hash(""), "");
    }

    #[test]
    fn space_around_it_is_not_part_of_it() {
        assert_eq!(short_hash(&format!("  {HASH}\n")), "0x4f2a9c…91c3");
    }

    #[test]
    fn a_hash_in_another_script_is_cut_between_characters() {
        // Never a panic on a multi-byte boundary, whatever is handed in.
        let odd = "é".repeat(20);
        assert_eq!(
            short_hash(&odd),
            format!("{}…{}", "é".repeat(6), "é".repeat(4))
        );
    }

    #[test]
    fn the_copy_press_says_what_became_of_a_copy() {
        let mut notice = ChainAction::new();
        assert_eq!(notice.copy.face(0.0), "Copy");
        notice.copy.note(CopyOutcome::Copied, 1.0);
        assert_eq!(notice.copy.face(1.5), "Copied");
        notice.copy.note(CopyOutcome::Refused, 2.0);
        assert_eq!(notice.copy.face(2.5), "Blocked");
    }
}
