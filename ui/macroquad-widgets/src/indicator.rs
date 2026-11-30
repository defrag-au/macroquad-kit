//! `Indicator` — one figure at a glance, in the colour that says how it stands, that opens the detail behind it when tapped: a chip a phone carries a row of where a desk shows whole panels.
//!
//! A small screen cannot hold a panel of figures over the picture it is about.
//! It can hold a row of these: each a short label over one figure, a mark in
//! the tone of how that figure stands ([`IndicatorTone`]), and a thumb-sized
//! target ([`IndicatorMetric::Target`]). Tapping one asks for its detail
//! ([`IndicatorAction::Toggle`]); what the detail is, and where it opens (a
//! [`crate::detail_sheet`] from the bottom, a [`crate::popover`] beside the
//! chip), is the host's.
//!
//! [`indicator_rects`] lays a set of them out in rows across a band or down a
//! column, every chip one width, so a row reads as one instrument rather than
//! a line of words of different lengths.
//!
//! Stateless: whether the detail is open is the host's, passed in as a
//! [`Disclosure`] so the chip can show it is the one open.

use macroquad::prelude::*;
use ui_theme::TextSize;

use crate::Painter;
use crate::painter::with_alpha;
use crate::shape::{fill_rounded, mix, stroke_rounded};
// The exact disc: an explicit import shadows the prelude's.
use crate::shape::draw_circle;

/// How what an indicator reads stands, and so the ink its mark is in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum IndicatorTone {
    /// Nothing to say: the mark in the muted ink.
    #[default]
    Quiet,
    /// Holding, as it should: the theme's success ink.
    Holding,
    /// Short, worth a second look: the warning ink.
    Watch,
    /// The one thing on screen that needs looking at: the error ink, on the
    /// figure as well as the mark.
    Alert,
}

impl IndicatorTone {
    /// The ink this tone marks in, on `p`'s theme.
    pub fn ink(self, p: &Painter) -> Color {
        let c = &p.theme.color;
        match self {
            Self::Quiet => c.text_muted,
            Self::Holding => c.success,
            Self::Watch => c.warning,
            Self::Alert => c.error,
        }
    }
}

/// Whether the detail behind an indicator is up.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Disclosure {
    #[default]
    Shut,
    /// Its detail is showing: the chip is drawn lit, as the one it belongs to.
    Open,
}

/// An indicator's measures, in points.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IndicatorMetric {
    /// The least side of a chip: a thumb, not a pointer (44 pt, as both phone
    /// platforms ask for).
    Target,
    /// Inside the chip, at its sides.
    Pad,
    /// Between chips.
    Gap,
    /// The chip's corner.
    Radius,
    /// The tone mark's radius.
    Mark,
    /// Between the label's line and the figure's.
    Leading,
}

impl IndicatorMetric {
    pub const fn points(self) -> f32 {
        match self {
            Self::Target => 44.0,
            Self::Pad => 10.0,
            Self::Gap => 6.0,
            Self::Radius => 10.0,
            Self::Mark => 3.5,
            Self::Leading => 5.0,
        }
    }
}

/// One indicator: a short label (set in capitals), its figure, how it stands,
/// and whether its detail is up.
#[derive(Clone, Copy, Debug)]
pub struct IndicatorVm<'a> {
    pub label: &'a str,
    pub figure: &'a str,
    pub tone: IndicatorTone,
    pub disclosure: Disclosure,
}

/// What a tap on an indicator asks of the host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IndicatorAction {
    /// Open its detail, or close it if it is the one open.
    Toggle,
}

/// How a set of indicators is laid in its area.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IndicatorFlow {
    /// Across, `per_row` to a row, rows going down.
    Rows { per_row: usize },
    /// Down one column as wide as the area.
    Column,
}

/// The rects of `count` indicators `height` tall in `area`, laid as `flow`
/// says, [`IndicatorMetric::Gap`] apart. Every chip in a row is one width.
/// `height` is held at [`IndicatorMetric::Target`] at least.
pub fn indicator_rects(area: Rect, count: usize, flow: IndicatorFlow, height: f32) -> Vec<Rect> {
    let gap = IndicatorMetric::Gap.points();
    let h = height.max(IndicatorMetric::Target.points());
    match flow {
        IndicatorFlow::Column => (0..count)
            .map(|k| Rect::new(area.x, area.y + k as f32 * (h + gap), area.w, h))
            .collect(),
        IndicatorFlow::Rows { per_row } => {
            let per_row = per_row.max(1);
            let w = (area.w - gap * (per_row - 1) as f32) / per_row as f32;
            (0..count)
                .map(|k| {
                    let (row, col) = (k / per_row, k % per_row);
                    Rect::new(
                        area.x + col as f32 * (w + gap),
                        area.y + row as f32 * (h + gap),
                        w,
                        h,
                    )
                })
                .collect()
        }
    }
}

/// How tall `count` indicators `height` tall take in `flow`.
pub fn indicator_extent(count: usize, flow: IndicatorFlow, height: f32) -> f32 {
    let gap = IndicatorMetric::Gap.points();
    let h = height.max(IndicatorMetric::Target.points());
    let lines = match flow {
        IndicatorFlow::Column => count,
        IndicatorFlow::Rows { per_row } => count.div_ceil(per_row.max(1)),
    };
    if lines == 0 {
        0.0
    } else {
        lines as f32 * h + (lines - 1) as f32 * gap
    }
}

/// The label's and the figure's point sizes.
fn sizes(p: &Painter) -> (f32, f32) {
    (p.size(TextSize::Xs), p.size(TextSize::Lg))
}

/// The width an indicator wants: its label or its figure, whichever is
/// wider, its mark and its padding. Never under [`IndicatorMetric::Target`].
pub fn indicator_width(p: &Painter, vm: &IndicatorVm) -> f32 {
    let (label, figure) = sizes(p);
    let text = p
        .measure(&vm.label.to_uppercase(), label)
        .width
        .max(p.measure_mono(vm.figure, figure).width);
    let mark = IndicatorMetric::Mark.points() * 2.0 + IndicatorMetric::Leading.points();
    (text + mark + IndicatorMetric::Pad.points() * 2.0).max(IndicatorMetric::Target.points())
}

/// Draw `vm` in `rect`. A tap on it asks for [`IndicatorAction::Toggle`].
pub fn indicator(p: &Painter, rect: Rect, vm: &IndicatorVm) -> Option<IndicatorAction> {
    let c = p.theme.color;
    let hit = p.interact(rect, true);
    let radius = IndicatorMetric::Radius.points();
    let lit = vm.disclosure == Disclosure::Open;
    let ground = match (lit, hit.pressed, hit.hover) {
        (true, _, _) => mix(c.bg_secondary, c.bg_highlight, 0.9),
        (false, true, _) => mix(c.bg_secondary, c.bg_highlight, 0.7),
        (false, false, true) => mix(c.bg_secondary, c.bg_highlight, 0.4),
        (false, false, false) => c.bg_secondary,
    };
    macroquad_text::dom::cover(rect, 1.0);
    fill_rounded(rect, radius, with_alpha(ground, 0.9));
    let border = match vm.disclosure {
        Disclosure::Open => with_alpha(c.text_primary, 0.7),
        Disclosure::Shut => c.border,
    };
    stroke_rounded(rect, radius, 1.0, border);

    let pad = IndicatorMetric::Pad.points();
    let mark_r = IndicatorMetric::Mark.points();
    let leading = IndicatorMetric::Leading.points();
    let (label_size, figure_size) = sizes(p);
    let ink = vm.tone.ink(p);
    // The label's capitals over the figure's, the pair centred in the chip.
    let (label_cap, figure_cap) = (p.cap_height(label_size), p.cap_height_mono(figure_size));
    let block = label_cap + leading * 1.4 + figure_cap;
    let top = rect.y + (rect.h - block) * 0.5;
    let x = rect.x + pad;
    draw_circle(x + mark_r, top + label_cap * 0.5, mark_r, ink);
    let text_x = x + mark_r * 2.0 + leading;
    let room = rect.right() - pad - text_x;
    let label = p.fit(&vm.label.to_uppercase(), label_size, room);
    p.text(&label, text_x, top + label_cap, label_size, c.text_muted);
    let figure_ink = match vm.tone {
        IndicatorTone::Alert => ink,
        IndicatorTone::Quiet | IndicatorTone::Holding | IndicatorTone::Watch => c.text_primary,
    };
    let figure = p.fit_mono(vm.figure, figure_size, rect.right() - pad - x);
    p.mono(&figure, x, top + block, figure_size, figure_ink);
    hit.clicked.then_some(IndicatorAction::Toggle)
}

#[cfg(test)]
mod tests {
    use super::*;

    const BAND: Rect = Rect {
        x: 12.0,
        y: 20.0,
        w: 366.0,
        h: 200.0,
    };

    #[test]
    fn a_row_of_four_shares_the_band_in_equal_widths_and_wraps() {
        let rects = indicator_rects(BAND, 6, IndicatorFlow::Rows { per_row: 4 }, 44.0);
        assert_eq!(rects.len(), 6);
        let gap = IndicatorMetric::Gap.points();
        assert!(
            (rects[3].right() - BAND.right()).abs() < 1e-3,
            "the row ends at the band's edge"
        );
        assert!((rects[1].x - rects[0].right() - gap).abs() < 1e-3);
        assert_eq!(rects[4].x, BAND.x, "the fifth starts the second row");
        assert_eq!(rects[4].y, BAND.y + 44.0 + gap);
        assert!(rects.iter().all(|r| r.w == rects[0].w));
    }

    #[test]
    fn a_chip_is_never_shorter_than_a_thumb() {
        let rects = indicator_rects(BAND, 2, IndicatorFlow::Column, 20.0);
        assert!(
            rects
                .iter()
                .all(|r| r.h >= IndicatorMetric::Target.points())
        );
        assert_eq!(
            indicator_extent(2, IndicatorFlow::Column, 20.0),
            IndicatorMetric::Target.points() * 2.0 + IndicatorMetric::Gap.points()
        );
    }

    #[test]
    fn the_extent_is_what_the_rects_take() {
        for (count, flow) in [
            (7, IndicatorFlow::Rows { per_row: 4 }),
            (4, IndicatorFlow::Rows { per_row: 4 }),
            (5, IndicatorFlow::Column),
        ] {
            let rects = indicator_rects(BAND, count, flow, 48.0);
            let bottom = rects.iter().map(|r| r.bottom()).fold(BAND.y, f32::max);
            assert!((bottom - BAND.y - indicator_extent(count, flow, 48.0)).abs() < 1e-3);
        }
        assert_eq!(indicator_extent(0, IndicatorFlow::Column, 48.0), 0.0);
    }
}
