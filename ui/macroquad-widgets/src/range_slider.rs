//! `RangeSlider` — pick a value anywhere in a range, in fine steps, with reference marks.
//!
//! [`crate::amount_slider`] snaps to a short ladder, which is right when only a few amounts
//! mean anything. Some choices are a dial instead — "82% of the floor" is as sensible as
//! 80% — and snapping to the ladder makes them impossible to fine-tune. This slider moves
//! continuously, rounding only to the caller's `step`, and its labelled ticks are a SCALE to
//! read against, not the only places it can land.
//!
//! ## Markers
//!
//! A marker is a thin coloured line across the track at a value, with a short label above
//! it: where something else sits on the same scale ("top offer 85%"). It answers "how does my
//! choice compare?" without a second control. A marker outside the range is drawn at the end
//! it lies beyond, so it is never silently lost — the label carries the real value.
//!
//! Like [`crate::amount_slider`], it is handed [`crate::Gesture::drag`], because it follows
//! the pointer while it is still down.

use macroquad::prelude::*;
// The exact disc: an explicit import shadows the prelude's twenty-sided one.
use crate::shape::draw_circle;
use ui_theme::TextSize;

use crate::{Painter, SliderStop, draw_rounded_rect, painter::with_alpha};

/// Distance from the rect's edges to the range's ends, so an end handle is not half outside.
const EDGE: f32 = 16.0;
const LABEL_GAP: f32 = 8.0;
const LABEL_STEP: TextSize = TextSize::Xs;
const TRACK_H: f32 = 5.0;
const HANDLE_R: f32 = 9.0;
/// How far a marker's line reaches above and below the track.
const MARKER_REACH: f32 = 8.0;
/// The track's distance below the top of the slider (or of its marker band).
const TRACK_TOP: f32 = 16.0;
/// The tick labels' band under the track.
const TICK_BAND: f32 = 32.0;

/// Where something else sits on the slider's scale.
pub struct SliderMarker {
    pub value: u64,
    /// Short: it sits above the track, centred on the line.
    pub label: String,
    /// A theme token, so the marker reads as what it marks.
    pub color: Color,
}

pub struct RangeSliderVm<'a> {
    pub min: u64,
    /// Above `min`; a range of one value draws but never moves.
    pub max: u64,
    /// What the value rounds to. 0 is treated as 1.
    pub step: u64,
    /// Clamped into the range wherever it is used.
    pub value: u64,
    /// Labelled positions to read the scale by; they are not snap points. Labels are placed
    /// in this order and one that would collide is dropped, so the most important comes first.
    pub ticks: &'a [SliderStop],
    pub markers: &'a [SliderMarker],
    /// A disabled slider still draws, dimmed, and never reports a change.
    pub enabled: bool,
}

impl RangeSliderVm<'_> {
    /// The height the slider needs at `width`: a band for marker labels when there are
    /// markers (a row per label that would otherwise overlap one), the track and handle, and
    /// the tick labels.
    pub fn height(&self, p: &Painter, width: f32) -> f32 {
        self.marker_band(p, width) + TICK_BAND
    }

    fn marker_band(&self, p: &Painter, width: f32) -> f32 {
        let rows = self
            .marker_labels(p, Rect::new(0.0, 0.0, width, 0.0))
            .iter()
            .map(|(_, row)| row + 1)
            .max()
            .unwrap_or(0);
        rows as f32 * (p.size(LABEL_STEP) + 4.0) + if rows > 0 { 2.0 } else { 0.0 }
    }

    /// Each marker label's left edge and row: the first row it fits on beside the labels
    /// already placed, in the order given.
    fn marker_labels(&self, p: &Painter, rect: Rect) -> Vec<(f32, usize)> {
        let range = (self.min, self.max.max(self.min));
        let size = p.size(LABEL_STEP);
        let mut placed: Vec<(f32, f32, usize)> = Vec::new();
        self.markers
            .iter()
            .map(|marker| {
                let w = p.measure(&marker.label, size).width;
                let x = x_of(rect, range, marker.value);
                let left = (x - w * 0.5).clamp(rect.x, (rect.x + rect.w - w).max(rect.x));
                let right = left + w;
                let row = (0..)
                    .find(|row| {
                        placed.iter().all(|(l, r, at)| {
                            at != row || right + LABEL_GAP < *l || left > *r + LABEL_GAP
                        })
                    })
                    .unwrap_or(0);
                placed.push((left, right, row));
                (left, row)
            })
            .collect()
    }
}

/// The x a value sits at, clamped to the ends.
fn x_of(rect: Rect, (min, max): (u64, u64), value: u64) -> f32 {
    let (a, b) = (rect.x + EDGE, rect.x + rect.w - EDGE);
    if max <= min {
        return a;
    }
    let t = (value.clamp(min, max) - min) as f32 / (max - min) as f32;
    a + (b - a) * t
}

/// The value at an x position, rounded to `step` and clamped to the range.
fn value_at(rect: Rect, (min, max): (u64, u64), step: u64, x: f32) -> u64 {
    let (a, b) = (rect.x + EDGE, rect.x + rect.w - EDGE);
    if max <= min || b <= a {
        return min;
    }
    let step = step.max(1);
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0) as f64;
    let raw = t * (max - min) as f64;
    let stepped = ((raw / step as f64).round() as u64).saturating_mul(step);
    (min + stepped).min(max)
}

/// Draw the slider and report a newly chosen value, or `None` if unchanged.
///
/// `rect`'s height should be [`RangeSliderVm::height`].
pub fn range_slider(
    p: &Painter,
    vm: &RangeSliderVm,
    drag: Option<Vec2>,
    rect: Rect,
) -> Option<u64> {
    let range = (vm.min, vm.max.max(vm.min));
    let value = vm.value.clamp(range.0, range.1);
    let c = &p.theme.color;

    let mut chosen = None;
    if vm.enabled {
        for at in drag.into_iter().chain(p.tap) {
            if rect.contains(at) {
                let v = value_at(rect, range, vm.step, at.x);
                if v != value {
                    chosen = Some(v);
                }
            }
        }
    }

    let dim = |c: Color| if vm.enabled { c } else { with_alpha(c, 0.35) };
    let label_size = p.size(LABEL_STEP);
    let band = vm.marker_band(p, rect.w);
    let track_y = rect.y + band + TRACK_TOP - TRACK_H * 0.5;
    let mid = track_y + TRACK_H * 0.5;
    let (a, b) = (rect.x + EDGE, rect.x + rect.w - EDGE);
    let handle_x = x_of(rect, range, value);

    draw_rounded_rect(
        a,
        track_y,
        b - a,
        TRACK_H,
        TRACK_H * 0.5,
        dim(c.bg_highlight),
    );
    if handle_x > a {
        draw_rounded_rect(
            a,
            track_y,
            handle_x - a,
            TRACK_H,
            TRACK_H * 0.5,
            dim(c.accent),
        );
    }
    for tick in vm.ticks {
        let x = x_of(rect, range, tick.value);
        let passed = tick.value <= value;
        draw_circle(
            x,
            mid,
            2.0,
            dim(if passed { c.accent } else { c.text_muted }),
        );
    }

    // Markers under the handle, so the handle stays grabbable where they meet.
    let row_h = label_size + 4.0;
    for (marker, (left, row)) in vm.markers.iter().zip(vm.marker_labels(p, rect)) {
        let x = x_of(rect, range, marker.value);
        draw_rectangle(
            x - 1.0,
            mid - MARKER_REACH,
            2.0,
            MARKER_REACH * 2.0,
            dim(marker.color),
        );
        p.text(
            &marker.label,
            left,
            p.top_baseline(rect.y + row as f32 * row_h, label_size),
            label_size,
            dim(marker.color),
        );
    }

    draw_circle(handle_x, mid, HANDLE_R, dim(c.accent));
    draw_circle(handle_x, mid, HANDLE_R * 0.45, dim(c.bg_primary));

    // Tick labels, skipping any that would collide with one already placed.
    let label_top = mid + TRACK_H * 0.5 + HANDLE_R + 2.0;
    let mut spans: Vec<(f32, f32)> = Vec::with_capacity(vm.ticks.len());
    for tick in vm.ticks {
        let w = p.measure(&tick.label, label_size).width;
        let cx = x_of(rect, range, tick.value);
        let (l, r) = (cx - w * 0.5, cx + w * 0.5);
        if spans
            .iter()
            .all(|(sl, sr)| r + LABEL_GAP < *sl || l > *sr + LABEL_GAP)
        {
            spans.push((l, r));
            p.text(
                &tick.label,
                l,
                p.top_baseline(label_top, label_size),
                label_size,
                dim(c.text_muted),
            );
        }
    }

    chosen
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect() -> Rect {
        Rect::new(20.0, 100.0, 300.0, 50.0)
    }

    #[test]
    fn the_ends_of_the_range_are_reachable_and_overshoot_clamps() {
        let r = rect();
        assert_eq!(value_at(r, (50, 300), 1, r.x - 500.0), 50);
        assert_eq!(value_at(r, (50, 300), 1, r.x + r.w + 500.0), 300);
        assert_eq!(x_of(r, (50, 300), 50), r.x + EDGE);
        assert_eq!(x_of(r, (50, 300), 300), r.x + r.w - EDGE);
    }

    /// The point of this slider: values between the ticks are reachable.
    #[test]
    fn values_between_ticks_are_reachable() {
        let r = rect();
        for v in [51u64, 82, 117, 299] {
            let x = x_of(r, (50, 300), v);
            assert_eq!(value_at(r, (50, 300), 1, x), v, "round trip of {v}");
        }
    }

    #[test]
    fn values_round_to_the_step() {
        let r = rect();
        let x = x_of(r, (0, 1000), 237);
        assert_eq!(value_at(r, (0, 1000), 10, x), 240);
    }

    /// Markers and values outside the range sit at the end they lie beyond.
    #[test]
    fn out_of_range_values_sit_at_the_ends() {
        let r = rect();
        assert_eq!(x_of(r, (50, 300), 10), r.x + EDGE);
        assert_eq!(x_of(r, (50, 300), 900), r.x + r.w - EDGE);
    }

    #[test]
    fn a_degenerate_range_is_not_a_division_by_zero() {
        let r = rect();
        assert_eq!(x_of(r, (5, 5), 5), r.x + EDGE);
        assert_eq!(value_at(r, (5, 5), 1, 999.0), 5);
        assert_eq!(value_at(r, (5, 9), 0, r.x + r.w), 9, "a zero step is one");
    }
}
