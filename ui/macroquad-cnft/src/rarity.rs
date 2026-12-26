//! How a card says how rare its asset is, without touching the art.
//!
//! The games convention (five tiers, each a hue, as the card's edge, with a
//! glow for the rarer) was tried here and did not hold up on NFT grids:
//!
//! - the art is already loud, so a coloured edge is lost against it or
//!   clashes with it;
//! - a grid of listings or of holdings is mostly one tier, so the hue says
//!   nothing about one card against its neighbours;
//! - "Epic" claims a cut the statistics do not make.
//!
//! So rarity has two marks, and only data earns the louder one:
//!
//! - **[`rank_mark`]**, at the end of the caption, always: the rank set
//!   louder the rarer the asset is — the heavy face and full brightness in
//!   the top tenth, `top 3%` there (the rank itself in the top 1%, which
//!   would otherwise all read the same), and the light face fading to muted
//!   below it. A `1/1` mark beside it for an asset carrying a trait no other
//!   asset has.
//! - **[`rank_badge`]**, on the art's top corner, only in the top tenth: for
//!   grail spotting on a grid of listings, where the caption's rank is too
//!   small to scan for. A dark pill with a gem and the same words as the
//!   mark, the gem and words in gold; in the top 1% the pill itself is gold.
//!   It is a price-tag-sized pill, not a plate, so it covers no more of the
//!   art than the price does and moves nothing else.
//! - **[`curated_frame`]**, only for an asset a collection's curator calls
//!   out (Perps' Leaders, its Hidden Commanders): a brass frame, the name in
//!   brass over the asset's in the caption ([`curated_name`]), and a slow
//!   foil sweep across the art ([`showcase_phase`]). Scarce, so it means
//!   something. Nothing is drawn on the art itself: a plate there covered
//!   it and moved the badges a card keeps at the art's foot.

use macroquad::prelude::*;
// The exact discs and rings: explicit imports shadow the prelude's.
use macroquad_widgets::shape::{draw_circle, draw_circle_lines};
use macroquad_widgets::{Align, Painter, fill_rounded, stroke_rounded, theme::with_alpha};
use ui_theme::TextSize;

/// Where an asset stands, as the marks read it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Standing<'a> {
    /// From 1, the rarest.
    pub rank: usize,
    /// How many are ranked; 0 when unknown.
    pub total: usize,
    /// The curator's tier it is in, if any (`"Leader"`).
    pub curated: Option<&'a str>,
    /// It carries a trait no other asset has.
    pub one_of_one: bool,
}

impl Standing<'_> {
    /// The share of the collection at least as rare, in percent (0, 100].
    pub fn percent(&self) -> f32 {
        match self.total {
            0 => 100.0,
            n => (self.rank.max(1) as f32 / n as f32 * 100.0).min(100.0),
        }
    }

    /// How rare, 0 (the commonest) to 1 (the top 1%), on a log scale: the
    /// top 1% stands as far from the top 10% as the top 10% does from
    /// everything.
    pub fn strength(&self) -> f32 {
        (1.0 - self.percent().log10() / 2.0).clamp(0.0, 1.0)
    }

    /// In the top tenth, where the mark is set heavy.
    pub fn notable(&self) -> bool {
        self.total > 0 && self.percent() <= 10.0
    }

    /// In the top 1%: a grail.
    pub fn grail(&self) -> bool {
        self.total > 0 && self.percent() <= 1.0
    }

    /// What the mark says: the rank in the top 1% and below the top tenth,
    /// `top N%` between.
    pub fn label(&self) -> String {
        let p = self.percent();
        match self.total > 0 && p > 1.0 && p <= 10.0 {
            true => format!("top {}%", p.ceil() as u32),
            false => format!("#{}", self.rank),
        }
    }
}

/// The brass of a curated frame and a `1/1` mark: a material, like a printed
/// card's, so not a theme token.
pub const BRASS: Color = Color::new(0.85, 0.76, 0.48, 1.0);

/// The rank at the right end of `caption`, as loud as the asset is rare, and
/// a `1/1` mark left of it for a one-of-one. Returns the width taken, so the
/// name can be fitted beside it.
pub fn rank_mark(p: &Painter, caption: Rect, s: &Standing) -> f32 {
    let c = p.theme.color;
    let label = s.label();
    let size = p.size(TextSize::Sm);
    let ink = mix(c.text_muted, c.text_primary, s.strength());
    let mut w = match s.notable() {
        // Nothing ranked (a collection without traits): no rank to show.
        _ if s.total == 0 => 0.0,
        true => {
            p.text_in(&label, caption, size, ink, Align::End);
            p.measure(&label, size).width
        }
        false => {
            p.mono_in(&label, caption, size, ink, Align::End);
            p.measure_mono(&label, size).width
        }
    };
    // A curated asset's frame already says it is special.
    if s.one_of_one && s.curated.is_none() {
        let size = p.size(TextSize::Xs);
        let text = "1/1";
        let mark_w = p.measure_mono(text, size).width + 10.0;
        let h = 16.0;
        let r = Rect::new(
            caption.right() - w - 6.0 - mark_w,
            caption.y + (caption.h - h) * 0.5,
            mark_w,
            h,
        );
        stroke_rounded(r, h * 0.5, 1.0, with_alpha(BRASS, 0.9));
        p.mono_in(text, r, size, BRASS, Align::Center);
        w += mark_w + 6.0;
    }
    w
}

/// The height of a [`rank_badge`].
pub const RANK_BADGE_H: f32 = 22.0;

/// How wide a [`rank_badge`] for `s` is, or `None` when it has none: below
/// the top tenth, or unranked.
pub fn rank_badge_width(p: &Painter, s: &Standing) -> Option<f32> {
    s.notable().then(|| {
        let size = p.size(TextSize::Sm);
        p.measure_mono(&s.label(), size).width + RANK_BADGE_H + 10.0
    })
}

/// The rank on the art, for an asset in the top tenth: a pill whose right
/// edge is at `top_right.x`, a gem then the mark's words ("#4", "top 6%").
/// Gold on dark, or dark on gold in the top 1%. Returns its rect, or `None`
/// (and draws nothing) below the top tenth.
pub fn rank_badge(p: &Painter, top_right: Vec2, s: &Standing) -> Option<Rect> {
    let c = p.theme.color;
    let w = rank_badge_width(p, s)?;
    let h = RANK_BADGE_H;
    let r = Rect::new(top_right.x - w, top_right.y, w, h);
    let (ground, ink) = match s.grail() {
        true => (with_alpha(c.accent_yellow, 0.96), c.bg_primary),
        false => (with_alpha(c.bg_primary, 0.86), c.accent_yellow),
    };
    fill_rounded(r, h * 0.5, ground);
    stroke_rounded(r, h * 0.5, 1.0, with_alpha(c.accent_yellow, 0.7));
    gem(vec2(r.x + h * 0.5 + 1.0, r.center().y), h * 0.28, ink);
    let words = Rect::new(r.x + h, r.y, w - h - 4.0, h);
    p.mono_in(&s.label(), words, p.size(TextSize::Sm), ink, Align::Center);
    Some(r)
}

/// A cut gem at `c`, `half` across each way: a flat table over a point.
fn gem(c: Vec2, half: f32, color: Color) {
    let crown = c.y - half * 0.35;
    let table = (
        vec2(c.x - half * 0.5, c.y - half * 0.8),
        vec2(c.x + half * 0.5, c.y - half * 0.8),
    );
    let girdle = (vec2(c.x - half, crown), vec2(c.x + half, crown));
    let point = vec2(c.x, c.y + half);
    draw_triangle(table.0, table.1, girdle.1, color);
    draw_triangle(table.0, girdle.1, girdle.0, color);
    draw_triangle(girdle.0, girdle.1, point, color);
}

/// A curated tier's frame round `card` (corners of `radius`): brass, with a
/// fainter line just inside it. Draw it after the card's own edge, in its
/// place.
///
/// The frame says "called out"; the name goes in the caption
/// ([`curated_name`]), never on the art. A plate on the art covered it and
/// moved whatever else a card keeps at the art's foot (a coverage badge, a
/// copy button), so a grid's badges no longer lined up card to card.
pub fn curated_frame(card: Rect, radius: f32) {
    stroke_rounded(card, radius, 2.0, BRASS);
    let inner = Rect::new(card.x + 3.0, card.y + 3.0, card.w - 6.0, card.h - 6.0);
    stroke_rounded(inner, (radius - 3.0).max(0.0), 1.0, with_alpha(BRASS, 0.35));
}

/// Seconds between a showcased card's foil sweeps.
pub const SHOWCASE_SECS: f32 = 7.0;

/// Where a showcased card's foil sweep is at `time`: a band crossing the art
/// for a second or so in every [`SHOWCASE_SECS`], `None` between passes.
/// Each card's pass is offset by `seed` (its asset name), so a grid of the
/// curated (a page of Leaders) catches the light a card at a time, never all
/// at once — foil on every card at once was the noise the kit's card shed.
pub fn showcase_phase(time: f64, seed: &str) -> Option<f32> {
    // FNV-1a: stable across runs and targets, so a capture is repeatable.
    let hash = seed.bytes().fold(0x811c_9dc5_u32, |h, b| {
        (h ^ u32::from(b)).wrapping_mul(0x0100_0193)
    });
    let offset = (hash % 10_000) as f64 / 10_000.0 * f64::from(SHOWCASE_SECS);
    let t = ((time + offset) % f64::from(SHOWCASE_SECS)) as f32;
    let pass = 1.4;
    (t < pass).then(|| t / pass * 1.6 - 0.3)
}

/// The showcase mark's diameter.
pub const SHOWCASE_MARK: f32 = 26.0;

/// The mark in the art's top-right corner that says a curated asset is
/// special without saying how: a four-point brass sparkle on a dark disc
/// ringed in brass, its right edge at `top_right.x`. The frame and caption
/// say "curated" quietly; on loud art they are easy to miss, and a mark in a
/// corner the grid keeps free is not. `phase` is the card's foil sweep
/// ([`showcase_phase`]): while it passes, the sparkle swells a little, so
/// the mark and the sweep read as one.
pub fn showcase_mark(top_right: Vec2, phase: Option<f32>) -> Rect {
    let d = SHOWCASE_MARK;
    let r = Rect::new(top_right.x - d, top_right.y, d, d);
    let c = r.center();
    draw_circle(c.x, c.y, d * 0.5, Color::new(0.05, 0.06, 0.09, 0.82));
    draw_circle_lines(c.x, c.y, d * 0.5 - 0.75, 1.5, BRASS);
    // Swells to 1.25× at the middle of the sweep's pass.
    let swell = phase.map_or(1.0, |t| {
        let mid = ((t + 0.3) / 1.6).clamp(0.0, 1.0);
        1.0 + 0.25 * (mid * std::f32::consts::PI).sin()
    });
    sparkle(c, d * 0.30 * swell, BRASS);
    r
}

/// A four-point star centred on `c`, its points `outer` from the centre.
fn sparkle(c: Vec2, outer: f32, color: Color) {
    let inner = outer * 0.3;
    let point = |i: usize| {
        let angle = i as f32 * std::f32::consts::FRAC_PI_4 - std::f32::consts::FRAC_PI_2;
        let len = if i.is_multiple_of(2) { outer } else { inner };
        c + vec2(angle.cos(), angle.sin()) * len
    };
    for i in 0..8 {
        draw_triangle(c, point(i), point((i + 1) % 8), color);
    }
}

/// A curated tier's name, small brass capitals against the start of `rect`,
/// cut to its width: the line over an asset's name in a card's caption.
pub fn curated_name(p: &Painter, rect: Rect, tier: &str) {
    let size = p.size(TextSize::Xs);
    let label = p.fit(&tier.to_uppercase(), size, rect.w);
    p.text_in(&label, rect, size, BRASS, Align::Start);
}

/// A curated tier's name as a tag: brass, rounded, dark capitals — for a
/// header beside the art rather than on it. Returns its rect.
pub fn curated_tag(p: &Painter, at: Vec2, tier: &str) -> Rect {
    let c = p.theme.color;
    let size = p.size(TextSize::Xs);
    let label = tier.to_uppercase();
    let r = Rect::new(at.x, at.y, p.measure(&label, size).width + 16.0, 22.0);
    fill_rounded(r, 11.0, BRASS);
    p.text_in(&label, r, size, c.bg_primary, Align::Center);
    r
}

fn mix(a: Color, b: Color, t: f32) -> Color {
    let t = t.clamp(0.0, 1.0);
    Color::new(
        a.r + (b.r - a.r) * t,
        a.g + (b.g - a.g) * t,
        a.b + (b.b - a.b) * t,
        a.a + (b.a - a.a) * t,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(rank: usize) -> Standing<'static> {
        Standing {
            rank,
            total: 6000,
            ..Standing::default()
        }
    }

    #[test]
    fn strength_is_logarithmic_and_bounded() {
        assert_eq!(at(1).strength(), 1.0);
        assert!((at(600).strength() - 0.5).abs() < 1e-3);
        assert_eq!(at(6000).strength(), 0.0);
    }

    #[test]
    fn the_top_one_percent_keeps_its_rank_and_the_tenth_says_its_share() {
        assert_eq!(at(1).label(), "#1");
        assert_eq!(at(52).label(), "#52");
        assert_eq!(at(170).label(), "top 3%");
        assert_eq!(at(466).label(), "top 8%");
        assert_eq!(at(1657).label(), "#1657");
        assert!(at(600).notable() && !at(601).notable());
    }

    #[test]
    fn a_grail_is_the_top_one_percent() {
        assert!(at(1).grail() && at(60).grail());
        assert!(!at(61).grail() && at(61).notable());
        assert!(!Standing::default().grail());
    }

    #[test]
    fn an_unranked_asset_is_never_notable() {
        let s = Standing {
            rank: 3,
            ..Standing::default()
        };
        assert!(!s.notable());
        assert_eq!(s.label(), "#3");
    }

    #[test]
    fn a_showcase_sweeps_briefly_and_cards_take_turns() {
        // Across one cycle, a card is lit for a short pass only.
        let lit = (0..700)
            .filter(|i| showcase_phase(f64::from(*i) * 0.01, "Perp3728").is_some())
            .count();
        assert!(lit > 100 && lit < 250, "lit {lit} of 700 hundredths");
        // Two cards are not lit in step.
        let together = (0..700)
            .filter(|i| {
                let t = f64::from(*i) * 0.01;
                showcase_phase(t, "Perp3728").is_some() && showcase_phase(t, "Perp0422").is_some()
            })
            .count();
        assert!(together < lit);
    }
}
