//! `Steps` — where a reader is along a fixed sequence: a segmented track for a glance, and a list of the steps by name with a mark beside each, joined by a rail
//!
//! Two pieces over one position ([`StepsAt`]), used together or apart:
//!
//! - [`step_track`]: one segment a step across a width. Done in the success
//!   ink, the current one in the accent, the rest in the ground. It says "four
//!   of nine" without a word.
//! - [`step_list`]: the steps by name down a column. Each row is a mark and a
//!   label on one midline; a rail joins the marks, in the success ink as far as
//!   the reader has come. The current step's label is in the display face, the
//!   others in the body face.
//!
//! A row's mark and its label are centred on the same line by the label's
//! capitals ([`Painter::mid_baseline`]), so they agree in any face and at any
//! size. A label too long for the column is cut with an ellipsis, never wrapped:
//! a row is one line, and [`step_list_extent`] is exact.
//!
//! Stateless and read-only: nothing here is pressed.

use macroquad::prelude::*;
use ui_theme::TextSize;

use crate::Painter;
use crate::painter::Face;
use crate::shape::fill_rounded;
// The exact disc: an explicit import shadows the prelude's.
use crate::shape::draw_circle;

/// Where the reader is along the sequence.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepsAt {
    /// On step `0`-based: every step before it is done.
    Step(usize),
    /// Past the last step: every step is done.
    Finished,
}

/// How one step stands, given where the reader is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepState {
    Done,
    Current,
    Ahead,
}

impl StepsAt {
    /// How step `index` stands.
    pub fn state(self, index: usize) -> StepState {
        match self {
            Self::Finished => StepState::Done,
            Self::Step(at) => match index.cmp(&at) {
                std::cmp::Ordering::Less => StepState::Done,
                std::cmp::Ordering::Equal => StepState::Current,
                std::cmp::Ordering::Greater => StepState::Ahead,
            },
        }
    }
}

impl StepState {
    /// The ink of this step's mark and track segment.
    fn mark(self, p: &Painter) -> Color {
        let c = &p.theme.color;
        match self {
            Self::Done => c.success,
            Self::Current => c.accent,
            Self::Ahead => c.bg_highlight,
        }
    }

    /// The ink and face of this step's label.
    fn label(self, p: &Painter) -> (Color, Face) {
        let c = &p.theme.color;
        match self {
            Self::Done => (c.text_secondary, Face::Body),
            Self::Current => (c.text_primary, Face::Display),
            Self::Ahead => (c.text_muted, Face::Body),
        }
    }
}

/// The measures of a track and a list, in points.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepMetric {
    /// A track segment's height.
    Track,
    /// Between track segments.
    TrackGap,
    /// A list row's height.
    Row,
    /// A list mark's radius; the current step's is [`StepMetric::MarkCurrent`].
    Mark,
    /// The current step's mark's radius.
    MarkCurrent,
    /// From the column's left edge to a label: the marks' column and its gap.
    Gutter,
    /// The rail's width.
    Rail,
}

impl StepMetric {
    pub const fn points(self) -> f32 {
        match self {
            Self::Track => 6.0,
            Self::TrackGap => 4.0,
            Self::Row => 26.0,
            Self::Mark => 3.5,
            Self::MarkCurrent => 5.0,
            Self::Gutter => 22.0,
            Self::Rail => 2.0,
        }
    }
}

/// The track of `count` steps across `w` from (`x`, `y`): [`StepMetric::Track`] tall.
pub fn step_track(p: &Painter, x: f32, y: f32, w: f32, count: usize, at: StepsAt) {
    if count == 0 {
        return;
    }
    let (h, gap) = (StepMetric::Track.points(), StepMetric::TrackGap.points());
    let seg = ((w - gap * (count - 1) as f32) / count as f32).max(1.0);
    for i in 0..count {
        let r = Rect::new(x + i as f32 * (seg + gap), y, seg, h);
        fill_rounded(r, h * 0.5, at.state(i).mark(p));
    }
}

/// How tall a list of `count` steps is.
pub fn step_list_extent(count: usize) -> f32 {
    count as f32 * StepMetric::Row.points()
}

/// The steps named `labels` down a column `w` wide from (`x`, `y`). Returns the
/// height drawn, [`step_list_extent`].
pub fn step_list(p: &Painter, x: f32, y: f32, w: f32, labels: &[&str], at: StepsAt) -> f32 {
    let c = p.theme.color;
    let row = StepMetric::Row.points();
    let gutter = StepMetric::Gutter.points();
    // Every mark on one column, wide enough for the largest.
    let mark_x = x + StepMetric::MarkCurrent.points();
    let size = p.size(TextSize::Sm);
    let mid = |i: usize| y + (i as f32 + 0.5) * row;

    // The rail first, under the marks: one stretch between each pair, done as
    // far as the step it leads to is reached.
    let rail = StepMetric::Rail.points();
    for i in 1..labels.len() {
        let reached = at.state(i) != StepState::Ahead;
        // A step to come is drawn in the border ink, not the track's ground: a mark 7 points
        // across in the ground's ink is lost on a card.
        let ink = match reached {
            true => c.success,
            false => c.border,
        };
        let r = Rect::new(mark_x - rail * 0.5, mid(i - 1), rail, row);
        fill_rounded(r, 0.0, ink);
    }

    for (i, label) in labels.iter().enumerate() {
        let state = at.state(i);
        let radius = match state {
            StepState::Current => StepMetric::MarkCurrent.points(),
            StepState::Done | StepState::Ahead => StepMetric::Mark.points(),
        };
        let mark = match state {
            StepState::Ahead => c.border,
            StepState::Done | StepState::Current => state.mark(p),
        };
        draw_circle(mark_x, mid(i), radius, mark);

        let (ink, face) = state.label(p);
        let text = p.fit_as(face, label, size, (w - gutter).max(0.0));
        let base = mid(i) + p.cap_height_as(face, size) * 0.5;
        p.draw_as(face, &text, x + gutter, base, size, ink);
    }
    step_list_extent(labels.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_before_the_current_are_done_and_those_after_are_ahead() {
        let at = StepsAt::Step(2);
        let states: Vec<StepState> = (0..4).map(|i| at.state(i)).collect();
        assert_eq!(
            states,
            [
                StepState::Done,
                StepState::Done,
                StepState::Current,
                StepState::Ahead
            ]
        );
    }

    #[test]
    fn a_finished_sequence_has_no_current_step() {
        assert!((0..4).all(|i| StepsAt::Finished.state(i) == StepState::Done));
    }

    #[test]
    fn a_list_is_a_row_a_step() {
        assert_eq!(step_list_extent(0), 0.0);
        assert_eq!(step_list_extent(9), 9.0 * StepMetric::Row.points());
    }
}
