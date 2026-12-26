//! Emoji: pictures inside a run of text.
//!
//! An app's fonts carry no emoji, and macroquad's rasteriser cannot draw a
//! colour emoji font anyway. So a run that holds one is split into text pieces
//! and emoji pieces ([`pieces`]): the text draws through the font as before,
//! and each emoji is a square picture, one grapheme cluster (a flag, a skin
//! tone, a family joined by ZWJs) per picture.
//!
//! On the web the page draws each picture once with the device's own emoji
//! font (`mqtext_emoji` in `js/text.js`), so it matches what the browser shows
//! in a text field, and it is kept as a texture per emoji and pixel size.
//! Native builds, captures included, have no such font: they draw a faint box
//! the size of the picture, so layout is the same on both.
//!
//! Measuring knows the same square ([`advance`], [`extent`]), so a pill or a
//! wrapped line leaves room for the picture rather than for the font's
//! missing-glyph box.

use macroquad::prelude::*;
use unicode_segmentation::UnicodeSegmentation;

/// An emoji's advance, and its square's side, as a share of the font size: a
/// little wider than a letter, as a browser draws one.
const ADVANCE: f32 = 1.15;
/// How far the square's centre sits above the baseline, as a share of the font
/// size: about the middle of a capital, so it lines up with the words beside it.
const RISE: f32 = 0.32;

/// One piece of a run: text the font draws, or one emoji.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Piece<'a> {
    Text(&'a str),
    Emoji(&'a str),
}

/// Whether `text` might hold an emoji: a cheap scan, so the common run of
/// plain text never segments. [`pieces`] gives the exact answer.
pub(crate) fn has_emoji(text: &str) -> bool {
    text.chars()
        .any(|c| presents_as_emoji(c) || c == VS16 || c == KEYCAP)
}

/// `text` split into text pieces and emoji, in order. Neighbouring text stays
/// one piece.
pub(crate) fn pieces(text: &str) -> Vec<Piece<'_>> {
    let mut out = Vec::new();
    let mut start = None;
    for (at, cluster) in text.grapheme_indices(true) {
        if is_emoji(cluster) {
            if let Some(s) = start.take() {
                out.push(Piece::Text(&text[s..at]));
            }
            out.push(Piece::Emoji(cluster));
        } else if start.is_none() {
            start = Some(at);
        }
    }
    if let Some(s) = start {
        out.push(Piece::Text(&text[s..]));
    }
    out
}

/// `text` without its emoji: what the font is asked to draw.
pub(crate) fn text_only(text: &str) -> String {
    pieces(text)
        .into_iter()
        .filter_map(|p| match p {
            Piece::Text(t) => Some(t),
            Piece::Emoji(_) => None,
        })
        .collect()
}

/// How far an emoji at font size `size` moves the pen.
pub(crate) fn advance(size: f32) -> f32 {
    size * ADVANCE
}

/// How far an emoji at font size `size` reaches above and below the baseline.
pub(crate) fn extent(size: f32) -> (f32, f32) {
    let half = advance(size) / 2.0;
    let mid = size * RISE;
    (mid + half, (half - mid).max(0.0))
}

/// Draw `cluster` at font size `size`, its pen at `at` on the baseline, where a
/// point covers `k` device pixels. `color` is the run's, for the native box.
pub(crate) fn draw(cluster: &str, size: f32, at: Vec2, k: f32, color: Color, alpha: f32) {
    let side = advance(size);
    let (above, _) = extent(size);
    let snap = |v: f32| (v * k).round() / k;
    let rect = Rect::new(snap(at.x), snap(at.y - above), side, side);
    let px = (side * k).round().clamp(4.0, MAX_PX) as u16;
    match picture(cluster, px) {
        Some(tex) => draw_texture_ex(
            &tex,
            rect.x,
            rect.y,
            Color::new(1.0, 1.0, 1.0, alpha),
            DrawTextureParams {
                dest_size: Some(vec2(side, side)),
                ..Default::default()
            },
        ),
        None => {
            let inset = side * 0.14;
            draw_rectangle_lines(
                rect.x + inset,
                rect.y + inset,
                side - inset * 2.0,
                side - inset * 2.0,
                (1.0 / k).max(side * 0.06),
                Color::new(color.r, color.g, color.b, color.a * alpha * 0.45),
            );
        }
    }
}

/// The largest picture asked for, in device pixels: a display heading's emoji
/// on a 3x phone, and a bound on what one cache entry costs.
const MAX_PX: f32 = 256.0;

const VS16: char = '\u{FE0F}';
const VS15: char = '\u{FE0E}';
const KEYCAP: char = '\u{20E3}';

/// Whether a grapheme cluster is an emoji to draw as a picture.
///
/// One that presents as an emoji by default (U+1F000 and up, and the handful
/// below it that do), a keycap, or any other non-ASCII character asking for
/// emoji presentation with U+FE0F. Text presentation (U+FE0E) always wins, and
/// symbols that are text by default — ★, ✓, ✕, arrows — stay with the font, so
/// a UI glyph the font has is never swapped for a picture.
pub(crate) fn is_emoji(cluster: &str) -> bool {
    let Some(first) = cluster.chars().next() else {
        return false;
    };
    if cluster.contains(VS15) {
        return false;
    }
    if cluster.contains(KEYCAP) || presents_as_emoji(first) {
        return true;
    }
    !first.is_ascii() && cluster.contains(VS16)
}

/// Characters with default emoji presentation (Unicode's `Emoji_Presentation`),
/// all of the supplementary emoji planes and the short list below them.
fn presents_as_emoji(c: char) -> bool {
    matches!(
        c as u32,
        0x1F000..=0x1FAFF
            | 0x231A..=0x231B
            | 0x23E9..=0x23EC
            | 0x23F0
            | 0x23F3
            | 0x25FD..=0x25FE
            | 0x2614..=0x2615
            | 0x2648..=0x2653
            | 0x267F
            | 0x2693
            | 0x26A1
            | 0x26AA..=0x26AB
            | 0x26BD..=0x26BE
            | 0x26C4..=0x26C5
            | 0x26CE
            | 0x26D4
            | 0x26EA
            | 0x26F2..=0x26F3
            | 0x26F5
            | 0x26FA
            | 0x26FD
            | 0x2705
            | 0x270A..=0x270B
            | 0x2728
            | 0x274C
            | 0x274E
            | 0x2753..=0x2755
            | 0x2757
            | 0x2795..=0x2797
            | 0x27B0
            | 0x27BF
            | 0x2B1B..=0x2B1C
            | 0x2B50
            | 0x2B55
    )
}

/// The picture of `cluster` at `px` square, drawn once and kept.
fn picture(cluster: &str, px: u16) -> Option<Texture2D> {
    use std::cell::RefCell;
    use std::collections::HashMap;

    thread_local! {
        /// Every emoji and size asked for, including the ones that could not
        /// be drawn, so a failure is not retried every frame.
        static PICTURES: RefCell<HashMap<(String, u16), Option<Texture2D>>> =
            RefCell::new(HashMap::new());
    }

    if let Some(hit) = PICTURES.with_borrow(|p| p.get(&(cluster.to_owned(), px)).cloned()) {
        return hit;
    }
    let made = rasterise(cluster, px).map(|rgba| {
        let tex = Texture2D::from_rgba8(px, px, &rgba);
        tex.set_filter(FilterMode::Linear);
        tex
    });
    PICTURES.with_borrow_mut(|p| p.insert((cluster.to_owned(), px), made.clone()));
    made
}

/// `cluster` drawn by the page with the device's emoji font, as `px`×`px` RGBA.
#[cfg(target_arch = "wasm32")]
fn rasterise(cluster: &str, px: u16) -> Option<Vec<u8>> {
    use sapp_jsutils::JsObject;

    #[link(wasm_import_module = "env")]
    unsafe extern "C" {
        fn mqtext_emoji(cluster: JsObject, px: u32) -> JsObject;
    }

    let js = unsafe { mqtext_emoji(JsObject::string(cluster), px as u32) };
    let mut rgba = Vec::new();
    js.to_byte_buffer(&mut rgba);
    let side = px as usize;
    (rgba.len() == side * side * 4).then_some(rgba)
}

/// Native builds have no emoji font: [`draw`] draws a box instead.
#[cfg(not(target_arch = "wasm32"))]
fn rasterise(_cluster: &str, _px: u16) -> Option<Vec<u8>> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_text_is_one_piece_and_never_segments() {
        assert!(!has_emoji("curiousfutures · 0x7b9a…a97ea ★ ✓ ✕ →"));
        assert_eq!(pieces("djo"), vec![Piece::Text("djo")]);
    }

    #[test]
    fn an_emoji_splits_the_run_around_it() {
        assert_eq!(
            pieces("curiousfutures 🔒 vault"),
            vec![
                Piece::Text("curiousfutures "),
                Piece::Emoji("🔒"),
                Piece::Text(" vault"),
            ]
        );
        assert_eq!(text_only("a🔒b"), "ab");
    }

    #[test]
    fn a_sequence_is_one_picture() {
        let family = "👨\u{200D}👩\u{200D}👧";
        let thumbs = "👍\u{1F3FD}";
        let flag = "🇦🇺";
        let heart = "❤\u{FE0F}";
        let keycap = "1\u{FE0F}\u{20E3}";
        for e in [family, thumbs, flag, heart, keycap] {
            assert_eq!(pieces(e), vec![Piece::Emoji(e)], "{e:?}");
        }
        assert_eq!(
            pieces(&format!("{flag}{flag}")),
            vec![Piece::Emoji(flag), Piece::Emoji(flag)]
        );
    }

    #[test]
    fn text_presentation_and_text_default_symbols_stay_with_the_font() {
        assert!(!is_emoji("❤"), "a bare heart is text by default");
        assert!(!is_emoji("⌚\u{FE0E}"), "U+FE0E asks for text");
        assert!(
            !is_emoji("1\u{FE0F}"),
            "an ASCII digit is not an emoji without its keycap"
        );
        assert!(is_emoji("⭐"));
        assert!(!is_emoji("★"));
    }

    #[test]
    fn the_square_sits_on_the_baseline_like_a_capital() {
        let (above, below) = extent(20.0);
        assert!((above + below - advance(20.0)).abs() < 1e-4);
        assert!(above > 20.0 * 0.75, "as tall as a capital");
        assert!(below < 20.0 * 0.3, "and no deeper than a descender");
    }
}
