//! `Popover` — a card that opens beside what was tapped and holds its detail: an optional title over the host's own content, kept on screen, pointing back at its anchor, and closed by a tap anywhere else.
//!
//! The landscape and desk counterpart of a [`crate::detail_sheet`]: where a
//! phone held upright raises the detail from the bottom edge, a phone on its
//! side has no height to spare, so the detail opens beside the chip that asked
//! for it. The card goes on the [`PopoverSide`] the host prefers, the opposite
//! side when that one has no room, and slides along the anchor to stay inside
//! its bounds. A small notch on the card's edge points back at the anchor.
//!
//! Two calls, as [`crate::note`] has: [`popover_rect`] places the card from
//! the size of the host's content (pure, so a host tests that its detail fits
//! without a window), and [`popover`] draws the card and hands back the room
//! inside it. What goes in that room is the host's.
//!
//! **Closing.** A tap outside both the card and its anchor is reported as
//! [`PopoverAction::Dismiss`]. A tap on the anchor is not: the anchor is the
//! host's own toggle, and reporting it as well would close and reopen the
//! card in one frame.
//!
//! Stateless: whether it is open, and what it is anchored to, are the host's.

use macroquad::prelude::*;
use ui_theme::TextSize;

use crate::Painter;
use crate::painter::with_alpha;
use crate::shape::{fill_rounded, mix, stroke_rounded};

/// Which side of its anchor a popover opens on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PopoverSide {
    /// Under it: a chip in a row along the top.
    #[default]
    Below,
    /// Over it: a chip in a row along the foot.
    Above,
    /// To its right: a chip in a column down the left.
    After,
    /// To its left: a chip in a column down the right.
    Before,
}

impl PopoverSide {
    /// The side across the anchor from this one.
    pub const fn opposite(self) -> Self {
        match self {
            Self::Below => Self::Above,
            Self::Above => Self::Below,
            Self::After => Self::Before,
            Self::Before => Self::After,
        }
    }
}

/// A popover's measures, in points.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PopoverMetric {
    /// Between the anchor and the card: room for the notch.
    Gap,
    /// Inside the card, on every side.
    Pad,
    /// The card's corner.
    Radius,
    /// The least the card keeps from its bounds' edges.
    Edge,
    /// The title's line, and the room under it.
    Title,
    /// How far the notch stands off the card.
    Notch,
}

impl PopoverMetric {
    pub const fn points(self) -> f32 {
        match self {
            Self::Gap => 10.0,
            Self::Pad => 14.0,
            Self::Radius => 14.0,
            Self::Edge => 8.0,
            Self::Title => 28.0,
            Self::Notch => 7.0,
        }
    }
}

/// What a popover holds: a title, the size of the host's content under it,
/// and the side it would rather open on.
#[derive(Clone, Copy, Debug)]
pub struct PopoverVm<'a> {
    pub title: Option<&'a str>,
    /// The host's content, in points: the card is this plus its padding and
    /// title.
    pub content: Vec2,
    pub side: PopoverSide,
}

impl PopoverVm<'_> {
    /// The whole card's size: the content, its padding and its title.
    pub fn card_size(&self) -> Vec2 {
        let pad = PopoverMetric::Pad.points();
        let title = match self.title {
            Some(_) => PopoverMetric::Title.points(),
            None => 0.0,
        };
        vec2(
            self.content.x + pad * 2.0,
            self.content.y + pad * 2.0 + title,
        )
    }
}

/// What a tap round an open popover asks of the host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PopoverAction {
    /// A tap outside the card and its anchor: close it.
    Dismiss,
}

/// Where a popover was drawn, and the room inside it.
#[derive(Clone, Copy, Debug)]
pub struct PopoverCard {
    pub rect: Rect,
    /// The side it opened on, after any flip.
    pub side: PopoverSide,
    /// Where the host draws: inside the padding, under the title.
    pub content: Rect,
    pub action: Option<PopoverAction>,
}

/// Room on `side` of `anchor` inside `bounds`, along the axis the card opens
/// on.
fn room(side: PopoverSide, anchor: Rect, bounds: Rect) -> f32 {
    let gap = PopoverMetric::Gap.points();
    let edge = PopoverMetric::Edge.points();
    match side {
        PopoverSide::Below => bounds.bottom() - edge - (anchor.bottom() + gap),
        PopoverSide::Above => anchor.y - gap - (bounds.y + edge),
        PopoverSide::After => bounds.right() - edge - (anchor.right() + gap),
        PopoverSide::Before => anchor.x - gap - (bounds.x + edge),
    }
}

/// Where a card of `size` goes beside `anchor` inside `bounds`: on `side`, on
/// the opposite side when `side` has no room for it, or on whichever has more
/// when neither does (cut to that room). Along the anchor it starts level with
/// the anchor's start and slides in from the bounds' edges. Returns the rect
/// and the side it took.
pub fn popover_rect(
    anchor: Rect,
    bounds: Rect,
    size: Vec2,
    side: PopoverSide,
) -> (Rect, PopoverSide) {
    let gap = PopoverMetric::Gap.points();
    let edge = PopoverMetric::Edge.points();
    let along = |s: PopoverSide| match s {
        PopoverSide::Below | PopoverSide::Above => size.y,
        PopoverSide::After | PopoverSide::Before => size.x,
    };
    let side = if room(side, anchor, bounds) >= along(side) {
        side
    } else if room(side.opposite(), anchor, bounds) >= along(side.opposite())
        || room(side.opposite(), anchor, bounds) > room(side, anchor, bounds)
    {
        side.opposite()
    } else {
        side
    };
    let span = room(side, anchor, bounds).max(0.0);
    // `min` then `max` rather than `clamp`: bounds narrower than the edges
    // would make the low end the higher one, and `clamp` panics on that.
    let slide = |start: f32, len: f32, lo: f32, hi: f32| start.min(hi - edge - len).max(lo + edge);
    let rect = match side {
        PopoverSide::Below | PopoverSide::Above => {
            let w = size.x.min(bounds.w - edge * 2.0).max(0.0);
            let h = size.y.min(span);
            let x = slide(anchor.x, w, bounds.x, bounds.right());
            let y = match side {
                PopoverSide::Below => anchor.bottom() + gap,
                _ => anchor.y - gap - h,
            };
            Rect::new(x, y, w, h)
        }
        PopoverSide::After | PopoverSide::Before => {
            let w = size.x.min(span);
            let h = size.y.min(bounds.h - edge * 2.0).max(0.0);
            let y = slide(anchor.y, h, bounds.y, bounds.bottom());
            let x = match side {
                PopoverSide::After => anchor.right() + gap,
                _ => anchor.x - gap - w,
            };
            Rect::new(x, y, w, h)
        }
    };
    (rect, side)
}

/// Draw the popover `vm` describes beside `anchor`, inside `bounds`: the card,
/// its notch toward the anchor, and its title. Returns where it went and the
/// room left for the host's content.
pub fn popover(p: &Painter, anchor: Rect, bounds: Rect, vm: &PopoverVm) -> PopoverCard {
    let c = p.theme.color;
    let (rect, side) = popover_rect(anchor, bounds, vm.card_size(), vm.side);
    let radius = PopoverMetric::Radius.points();
    // A plain dark plate a few points down, as a note's: no blur to own.
    fill_rounded(
        Rect::new(rect.x - 1.0, rect.y + 3.0, rect.w + 2.0, rect.h + 3.0),
        radius + 1.0,
        with_alpha(BLACK, 0.28),
    );
    macroquad_text::dom::cover(rect, 1.0);
    let ground = mix(c.bg_secondary, c.bg_highlight, 0.25);
    notch(rect, anchor, side, ground);
    fill_rounded(rect, radius, ground);
    stroke_rounded(rect, radius, 1.0, c.border);

    let pad = PopoverMetric::Pad.points();
    let mut top = rect.y + pad;
    if let Some(title) = vm.title {
        let size = p.size(TextSize::Lg);
        let band = Rect::new(
            rect.x + pad,
            top,
            rect.w - pad * 2.0,
            PopoverMetric::Title.points() - pad * 0.5,
        );
        let fitted = p.fit(title, size, band.w);
        p.text_mid(&fitted, band.x, band.y + band.h * 0.5, size, c.text_primary);
        top += PopoverMetric::Title.points();
    }
    let content = Rect::new(
        rect.x + pad,
        top,
        rect.w - pad * 2.0,
        (rect.bottom() - pad - top).max(0.0),
    );
    let action = p
        .tap
        .filter(|t| !rect.contains(*t) && !anchor.contains(*t))
        .map(|_| PopoverAction::Dismiss);
    PopoverCard {
        rect,
        side,
        content,
        action,
    }
}

/// The notch on `rect`'s edge facing `anchor`, at the anchor's middle where
/// that is on the card's edge, else as near it as the corner allows.
fn notch(rect: Rect, anchor: Rect, side: PopoverSide, ground: Color) {
    let n = PopoverMetric::Notch.points();
    let inset = PopoverMetric::Radius.points() + n;
    let mid = anchor.center();
    let (a, b, tip) = match side {
        PopoverSide::After | PopoverSide::Before => {
            let y = mid.y.min(rect.bottom() - inset).max(rect.y + inset);
            let x = match side {
                PopoverSide::After => rect.x,
                _ => rect.right(),
            };
            let out = match side {
                PopoverSide::After => -n,
                _ => n,
            };
            (vec2(x, y - n), vec2(x, y + n), vec2(x + out, y))
        }
        PopoverSide::Below | PopoverSide::Above => {
            let x = mid.x.min(rect.right() - inset).max(rect.x + inset);
            let y = match side {
                PopoverSide::Below => rect.y,
                _ => rect.bottom(),
            };
            let out = match side {
                PopoverSide::Below => -n,
                _ => n,
            };
            (vec2(x - n, y), vec2(x + n, y), vec2(x, y + out))
        }
    };
    draw_triangle(a, b, tip, ground);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A phone on its side.
    const BOUNDS: Rect = Rect {
        x: 0.0,
        y: 0.0,
        w: 844.0,
        h: 390.0,
    };

    #[test]
    fn it_opens_on_the_side_asked_for_level_with_its_anchor() {
        let chip = Rect::new(12.0, 60.0, 110.0, 44.0);
        let (r, side) = popover_rect(chip, BOUNDS, vec2(280.0, 200.0), PopoverSide::After);
        assert_eq!(side, PopoverSide::After);
        assert_eq!(r.x, chip.right() + PopoverMetric::Gap.points());
        assert_eq!(r.y, chip.y);
        assert_eq!((r.w, r.h), (280.0, 200.0));
    }

    #[test]
    fn with_no_room_it_flips_to_the_other_side() {
        let chip = Rect::new(BOUNDS.right() - 122.0, 60.0, 110.0, 44.0);
        let (r, side) = popover_rect(chip, BOUNDS, vec2(280.0, 200.0), PopoverSide::After);
        assert_eq!(side, PopoverSide::Before);
        assert_eq!(r.right(), chip.x - PopoverMetric::Gap.points());
    }

    #[test]
    fn it_slides_along_its_anchor_to_stay_inside_the_bounds() {
        // The last chip of a column, near the foot: the card cannot start
        // level with it, so it rises until its foot clears the edge.
        let chip = Rect::new(12.0, 330.0, 110.0, 44.0);
        let (r, _) = popover_rect(chip, BOUNDS, vec2(280.0, 200.0), PopoverSide::After);
        assert_eq!(r.bottom(), BOUNDS.bottom() - PopoverMetric::Edge.points());
    }

    #[test]
    fn taller_than_the_bounds_it_is_cut_to_them() {
        let chip = Rect::new(12.0, 60.0, 110.0, 44.0);
        let (r, _) = popover_rect(chip, BOUNDS, vec2(280.0, 900.0), PopoverSide::After);
        assert!(r.y >= BOUNDS.y + PopoverMetric::Edge.points());
        assert!(r.bottom() <= BOUNDS.bottom() - PopoverMetric::Edge.points());
    }

    #[test]
    fn below_a_row_it_drops_under_and_keeps_off_the_right_edge() {
        let desk = Rect::new(0.0, 0.0, 1280.0, 720.0);
        let chip = Rect::new(1180.0, 14.0, 90.0, 44.0);
        let (r, side) = popover_rect(chip, desk, vec2(300.0, 240.0), PopoverSide::Below);
        assert_eq!(side, PopoverSide::Below);
        assert_eq!(r.y, chip.bottom() + PopoverMetric::Gap.points());
        assert_eq!(r.right(), desk.right() - PopoverMetric::Edge.points());
    }

    #[test]
    fn the_card_is_its_content_padded_and_titled() {
        let pad = PopoverMetric::Pad.points();
        let bare = PopoverVm {
            title: None,
            content: vec2(200.0, 100.0),
            side: PopoverSide::Below,
        };
        assert_eq!(bare.card_size(), vec2(200.0 + pad * 2.0, 100.0 + pad * 2.0));
        let titled = PopoverVm {
            title: Some("Power"),
            ..bare
        };
        assert_eq!(
            titled.card_size().y - bare.card_size().y,
            PopoverMetric::Title.points()
        );
    }

    #[test]
    fn narrow_bounds_do_not_panic() {
        let narrow = Rect::new(0.0, 0.0, 10.0, 10.0);
        let (r, _) = popover_rect(
            Rect::new(2.0, 2.0, 4.0, 4.0),
            narrow,
            vec2(100.0, 100.0),
            PopoverSide::After,
        );
        assert!(r.w >= 0.0 && r.h >= 0.0);
    }
}
