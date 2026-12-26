//! Stories for `indicator`, the glanceable chip, and `popover`, the card that
//! opens beside it: each at a phone's width and a desk's.
//!
//! The figures are a small town's readings, the shape a game's HUD hands over:
//! a clock, counts, a grid's standing and the needs it is short of. Tap a chip
//! to open or close its detail; a tap anywhere else closes it.

use macroquad::prelude::*;
use macroquad_widgets::{
    Align, Disclosure, IndicatorAction, IndicatorFlow, IndicatorTone, IndicatorVm, Painter,
    PopoverAction, PopoverSide, PopoverVm, StepsAt, TextSize, edge, indicator, indicator_extent,
    indicator_rects, popover, step_list, step_list_extent, step_track,
};

use crate::text_stories::Width;

/// Which piece a story shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IndicatorView {
    /// A HUD's worth of chips in rows (and, on the desk, a column), and the
    /// four tones shut and open.
    Chips,
    /// Chips whose details open as popovers: under a row, beside a column at
    /// the left, and flipped beside a column at the right edge.
    Popover,
    /// `steps`: the track and the list at the start, the middle and the end of
    /// a sequence, and a column too narrow for its labels.
    Steps,
}

/// A sequence for the steps story: short and long names, with and without
/// descenders, so a label that sat off its mark's line would show.
const STEPS: [&str; 6] = [
    "Set up",
    "Trait list locked",
    "Minted",
    "Fixes final",
    "Commit ready to sign",
    "Revealed",
];

/// One reading: a chip's face and the lines of its detail.
struct Reading {
    label: &'static str,
    figure: &'static str,
    tone: IndicatorTone,
    detail: &'static [(&'static str, &'static str)],
}

const READINGS: [Reading; 8] = [
    Reading {
        label: "Day 23",
        figure: "23:48",
        tone: IndicatorTone::Quiet,
        detail: &[("Shift", "night"), ("Dusk", "19:10"), ("Dawn", "05:40")],
    },
    Reading {
        label: "Boxes",
        figure: "248",
        tone: IndicatorTone::Holding,
        detail: &[("Today", "+5"), ("Residents", "362"), ("Fitting out", "1")],
    },
    Reading {
        label: "Grid",
        figure: "shedding",
        tone: IndicatorTone::Alert,
        detail: &[
            ("Load served", "28.1 / 30.8"),
            ("Generation", "49.1 / 92.0"),
            ("Cut", "street, trade"),
        ],
    },
    Reading {
        label: "Water",
        figure: "76%",
        tone: IndicatorTone::Watch,
        detail: &[("Met", "63.3"), ("Demand", "83.0"), ("Pledged", "72.0")],
    },
    Reading {
        label: "Food",
        figure: "100%",
        tone: IndicatorTone::Holding,
        detail: &[("Met", "81.4"), ("Demand", "81.4")],
    },
    Reading {
        label: "Battery",
        figure: "64%",
        tone: IndicatorTone::Holding,
        detail: &[("Boxes", "4"), ("Charging", "no")],
    },
    Reading {
        label: "Lit nights",
        figure: "12",
        tone: IndicatorTone::Quiet,
        detail: &[("Best", "12"), ("Longest dark", "15h 23m")],
    },
    Reading {
        label: "Log",
        figure: "3",
        tone: IndicatorTone::Quiet,
        detail: &[
            ("14:50", "Battery box online"),
            ("05:45", "Night fully lit"),
            ("05:10", "Solar rack raised"),
        ],
    },
];

/// Which chip of a group has its detail up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Open {
    Nothing,
    Chip(usize),
}

impl Open {
    fn disclosure(self, k: usize) -> Disclosure {
        match self {
            Self::Chip(open) if open == k => Disclosure::Open,
            _ => Disclosure::Shut,
        }
    }

    /// A tap on chip `k`: open it, or close it if it is the one open.
    fn toggled(self, k: usize) -> Self {
        match self {
            Self::Chip(open) if open == k => Self::Nothing,
            _ => Self::Chip(k),
        }
    }
}

pub struct IndicatorStory {
    view: IndicatorView,
    width: Width,
    /// Each group's open chip: the row, the left column, the right column.
    open: [Open; 3],
}

/// The room a popover's detail line takes.
const DETAIL_LINE: f32 = 22.0;

impl IndicatorStory {
    pub fn new(view: IndicatorView, width: Width) -> Self {
        // Opened as a reader would find them, so a capture shows each form.
        let open = match view {
            IndicatorView::Chips => [Open::Chip(2), Open::Nothing, Open::Nothing],
            IndicatorView::Popover => [Open::Chip(3), Open::Chip(1), Open::Chip(2)],
            IndicatorView::Steps => [Open::Nothing; 3],
        };
        Self { view, width, open }
    }

    pub fn canvas(&self) -> Vec2 {
        let h = match (self.view, self.width) {
            (IndicatorView::Chips, Width::Phone) => 520.0,
            (IndicatorView::Chips, Width::Desk) => 420.0,
            (IndicatorView::Popover, Width::Phone) => 844.0,
            (IndicatorView::Popover, Width::Desk) => 620.0,
            (IndicatorView::Steps, Width::Phone) => 844.0,
            (IndicatorView::Steps, Width::Desk) => 300.0,
        };
        vec2(self.width.points(), h)
    }

    pub fn draw(&mut self, p: &Painter, area: Rect) {
        let canvas = self.canvas();
        let area = Rect::new(area.x, area.y, canvas.x.min(area.w), canvas.y.min(area.h));
        match self.view {
            IndicatorView::Chips => self.chips(p, area),
            IndicatorView::Popover => self.popovers(p, area),
            IndicatorView::Steps => self.steps(p, area),
        }
    }

    /// The same sequence at four positions: down the page on a phone, side by
    /// side on a desk. The last is a column too narrow for its labels.
    fn steps(&self, p: &Painter, area: Rect) {
        let shown = [
            ("the first step", StepsAt::Step(0), 240.0),
            ("part way", StepsAt::Step(3), 240.0),
            ("finished", StepsAt::Finished, 240.0),
            ("a narrow column cuts a label", StepsAt::Step(4), 120.0),
        ];
        let block = 24.0 + 16.0 + step_list_extent(STEPS.len()) + 24.0;
        let column = 260.0;
        for (i, (title, at, w)) in shown.into_iter().enumerate() {
            let (x, y) = match self.width {
                Width::Phone => (area.x, area.y + i as f32 * block),
                Width::Desk => (area.x + i as f32 * column, area.y),
            };
            heading(p, Rect::new(x, y, column, 0.0), y, title);
            step_track(p, x, y + 24.0, w, STEPS.len(), at);
            step_list(p, x, y + 24.0 + 16.0, w, &STEPS, at);
        }
    }

    fn chips(&mut self, p: &Painter, area: Rect) {
        let per_row = match self.width {
            Width::Phone => 4,
            Width::Desk => 8,
        };
        let mut y = area.y;
        heading(
            p,
            area,
            y,
            "a HUD's readings: one row on a desk, two on a phone",
        );
        y += 24.0;
        let flow = IndicatorFlow::Rows { per_row };
        let band = Rect::new(area.x, y, area.w, 0.0);
        let rects = indicator_rects(band, READINGS.len(), flow, 48.0);
        self.group(p, 0, &rects);
        y += indicator_extent(READINGS.len(), flow, 48.0) + 28.0;

        heading(p, area, y, "the four tones, shut and open");
        y += 24.0;
        let tones = [
            ("Quiet", IndicatorTone::Quiet),
            ("Holding", IndicatorTone::Holding),
            ("Watch", IndicatorTone::Watch),
            ("Alert", IndicatorTone::Alert),
        ];
        let flow = IndicatorFlow::Rows { per_row: 4 };
        for disclosure in [Disclosure::Shut, Disclosure::Open] {
            let band = Rect::new(area.x, y, area.w.min(560.0), 0.0);
            for ((name, tone), r) in tones.iter().zip(indicator_rects(band, 4, flow, 48.0)) {
                let vm = IndicatorVm {
                    label: name,
                    figure: "92%",
                    tone: *tone,
                    disclosure,
                };
                indicator(p, r, &vm);
            }
            y += indicator_extent(4, flow, 48.0) + 8.0;
        }
        y += 20.0;

        heading(p, area, y, "a narrow chip cuts its label, never its edge");
        y += 24.0;
        let narrow = Rect::new(area.x, y, 74.0, 48.0);
        let vm = IndicatorVm {
            label: "Citizens asleep",
            figure: "233 of 240",
            tone: IndicatorTone::Quiet,
            disclosure: Disclosure::Shut,
        };
        indicator(p, narrow, &vm);
    }

    fn popovers(&mut self, p: &Painter, area: Rect) {
        let c = p.theme.color;
        edge(area, 2.0, c.border);
        let inner = Rect::new(area.x + 12.0, area.y + 12.0, area.w - 24.0, area.h - 24.0);
        let chip_w = match self.width {
            Width::Phone => 96.0,
            Width::Desk => 120.0,
        };
        // A row along the top: its details drop under it.
        let row = Rect::new(inner.x, inner.y, inner.w, 0.0);
        let per_row = match self.width {
            Width::Phone => 4,
            Width::Desk => 8,
        };
        let row_rects = indicator_rects(row, 4, IndicatorFlow::Rows { per_row }, 48.0);
        // A column down each side, under the row: details open beside them,
        // the right one's flipped to its left by the edge.
        let top = inner.y
            + 48.0
            + 24.0
            + match self.width {
                Width::Phone => 180.0,
                Width::Desk => 0.0,
            };
        // On a phone the two columns are staggered: side by side, each one's
        // card would open over the other column.
        let stagger = match self.width {
            Width::Phone => 230.0,
            Width::Desk => 0.0,
        };
        let left = Rect::new(inner.x, top, chip_w, 0.0);
        let right = Rect::new(inner.right() - chip_w, top + stagger, chip_w, 0.0);
        let left_rects = indicator_rects(left, 3, IndicatorFlow::Column, 48.0);
        let right_rects = indicator_rects(right, 3, IndicatorFlow::Column, 48.0);

        // Chips first, then the cards over them; a tap that lands on a card
        // is the card's, so the chips under it take the tap only when no card
        // covers it.
        let groups: [(&[Rect], usize, PopoverSide); 3] = [
            (&row_rects, 0, PopoverSide::Below),
            (&left_rects, 4, PopoverSide::After),
            (&right_rects, 5, PopoverSide::After),
        ];
        for (g, (rects, first, _)) in groups.iter().enumerate() {
            for (k, r) in rects.iter().enumerate() {
                let reading = &READINGS[(first + k) % READINGS.len()];
                let vm = IndicatorVm {
                    label: reading.label,
                    figure: reading.figure,
                    tone: reading.tone,
                    disclosure: self.open[g].disclosure(k),
                };
                if indicator(p, *r, &vm) == Some(IndicatorAction::Toggle) {
                    self.open[g] = self.open[g].toggled(k);
                }
            }
        }
        for (g, (rects, first, side)) in groups.iter().enumerate() {
            let Open::Chip(k) = self.open[g] else {
                continue;
            };
            let reading = &READINGS[(first + k) % READINGS.len()];
            let vm = PopoverVm {
                title: Some(reading.label),
                content: vec2(220.0, reading.detail.len() as f32 * DETAIL_LINE),
                side: *side,
            };
            let card = popover(p, rects[k], area, &vm);
            let size = p.size(TextSize::Md);
            for (n, (label, value)) in reading.detail.iter().enumerate() {
                let line = Rect::new(
                    card.content.x,
                    card.content.y + n as f32 * DETAIL_LINE,
                    card.content.w,
                    DETAIL_LINE,
                );
                p.body_in(label, line, size, c.text_muted, Align::Start);
                p.mono_in(value, line, size, c.text_primary, Align::End);
            }
            if card.action == Some(PopoverAction::Dismiss) {
                self.open[g] = Open::Nothing;
            }
        }
    }

    /// One group of chips over the readings, its open one lit.
    fn group(&mut self, p: &Painter, g: usize, rects: &[Rect]) {
        for (k, (r, reading)) in rects.iter().zip(READINGS.iter()).enumerate() {
            let vm = IndicatorVm {
                label: reading.label,
                figure: reading.figure,
                tone: reading.tone,
                disclosure: self.open[g].disclosure(k),
            };
            if indicator(p, *r, &vm) == Some(IndicatorAction::Toggle) {
                self.open[g] = self.open[g].toggled(k);
            }
        }
    }
}

/// A section's heading at `y`.
fn heading(p: &Painter, area: Rect, y: f32, text: &str) {
    let r = Rect::new(area.x, y, area.w, 18.0);
    p.text_in(
        text,
        r,
        p.size(TextSize::Sm),
        p.theme.color.text_muted,
        Align::Start,
    );
}
