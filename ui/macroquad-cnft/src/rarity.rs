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
//! - **[`curated_frame`]**, only for an asset a collection's curator ranks
//!   above every statistic (Perps' Leaders): a brass frame and the tier's
//!   name on a plate at the art's foot. Scarce, so it means something.

use macroquad::prelude::*;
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

/// A curated tier's frame round `card` (corners of `radius`), and the tier's
/// name on a brass plate at the foot of `art`. Draw it after the card's own
/// edge, in its place.
pub fn curated_frame(p: &Painter, card: Rect, art: Rect, radius: f32, tier: &str) {
    let c = p.theme.color;
    stroke_rounded(card, radius, 2.0, BRASS);
    let inner = Rect::new(card.x + 3.0, card.y + 3.0, card.w - 6.0, card.h - 6.0);
    stroke_rounded(inner, (radius - 3.0).max(0.0), 1.0, with_alpha(BRASS, 0.35));
    let size = p.size(TextSize::Xs);
    let label = tier.to_uppercase();
    let w = p.measure(&label, size).width + 16.0;
    let plate = Rect::new(art.x + 8.0, art.bottom() - 28.0, w, 20.0);
    fill_rounded(plate, 10.0, BRASS);
    p.text_in(&label, plate, size, c.bg_primary, Align::Center);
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
    fn an_unranked_asset_is_never_notable() {
        let s = Standing {
            rank: 3,
            ..Standing::default()
        };
        assert!(!s.notable());
        assert_eq!(s.label(), "#3");
    }
}
