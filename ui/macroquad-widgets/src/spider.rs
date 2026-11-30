//! `spider_chart` — values on N axes round a centre (a radar or spider
//! chart): web rings, a spoke per axis, and a smooth closed curve through the
//! values, filled faintly, with a dot on each.
//!
//! Made for a profile, not a measurement: an NFT's rarity in each trait
//! category, where the eye wants the shape — which way it leans, how far it
//! reaches — before any one number. So:
//!
//! - **Each axis is 0 at the centre and 1 at the rim.** The host normalises.
//! - **An axis with no value** (an asset without that category) keeps its
//!   spoke and label, muted, and the curve passes it by: a gap the eye sees as
//!   a gap, not a zero that drags the shape inward.
//! - **Labels are short**: a number keyed to a legend the host draws, where a
//!   category name would crowd the rim at eight axes.
//! - **One axis can be lit**: the host's hover over its legend row, so the two
//!   point at each other.
//!
//! Stateless, as every widget here.

use std::f32::consts::{FRAC_PI_2, TAU};

use macroquad::prelude::*;

use crate::shape::draw_circle;
use crate::theme::with_alpha;
use crate::{Align, Painter};
use ui_theme::TextSize;

/// One axis.
#[derive(Clone, Debug, PartialEq)]
pub struct SpiderAxis {
    /// At the rim: short, a number or a letter.
    pub label: String,
    /// 0 to 1; `None` where the subject has nothing on this axis.
    pub value: Option<f32>,
}

/// What the chart draws.
#[derive(Clone, Copy, Debug)]
pub struct SpiderVm<'a> {
    pub axes: &'a [SpiderAxis],
    /// The curve's ink; `None` is the theme's cyan.
    pub ink: Option<Color>,
    /// Web rings, evenly spaced to the rim.
    pub rings: u32,
    /// The axis to light, by index.
    pub lit: Option<usize>,
}

impl<'a> SpiderVm<'a> {
    pub fn new(axes: &'a [SpiderAxis]) -> Self {
        Self {
            axes,
            ink: None,
            rings: 4,
            lit: None,
        }
    }

    pub fn ink(mut self, ink: Color) -> Self {
        self.ink = Some(ink);
        self
    }

    pub fn lit(mut self, axis: Option<usize>) -> Self {
        self.lit = axis;
        self
    }
}

/// How far the labels sit outside the rim, as a share of the radius.
const LABEL_AT: f32 = 1.16;

/// The radius a chart in `square` gets, leaving room for its labels.
pub fn spider_radius(p: &Painter, square: Rect) -> f32 {
    let label = p.size(TextSize::Xs) * 1.4;
    (square.w.min(square.h) * 0.5 - label).max(0.0) / LABEL_AT.max(1.0)
}

/// Draw the chart in `square`, centred. Fewer than three axes draws nothing:
/// two points make a line, not a shape.
pub fn spider_chart(p: &Painter, vm: &SpiderVm, square: Rect) {
    let n = vm.axes.len();
    if n < 3 {
        return;
    }
    let c = p.theme.color;
    let ink = vm.ink.unwrap_or(c.accent_cyan);
    let centre = square.center();
    let r = spider_radius(p, square);
    let point = |i: usize, frac: f32| {
        let angle = -FRAC_PI_2 + i as f32 * TAU / n as f32;
        centre + vec2(angle.cos(), angle.sin()) * r * frac
    };

    // The web: rings, then spokes, faint.
    let web = with_alpha(c.text_muted, 0.22);
    for ring in 1..=vm.rings.max(1) {
        let frac = ring as f32 / vm.rings.max(1) as f32;
        for i in 0..n {
            let (a, b) = (point(i, frac), point((i + 1) % n, frac));
            draw_line(a.x, a.y, b.x, b.y, 1.0, web);
        }
    }
    for i in 0..n {
        let (a, b) = (centre, point(i, 1.0));
        let (spoke, width) = match vm.lit == Some(i) {
            true => (with_alpha(ink, 0.9), 2.0),
            false => (web, 1.0),
        };
        draw_line(a.x, a.y, b.x, b.y, width, spoke);
    }

    // The curve through the axes that have a value, smoothed, and filled
    // faintly from the centre so the shape reads as an area.
    let present: Vec<Vec2> = vm
        .axes
        .iter()
        .enumerate()
        .filter_map(|(i, a)| a.value.map(|v| point(i, v.clamp(0.0, 1.0))))
        .collect();
    let curve = smooth_closed(&present, 0.3, 12);
    if curve.len() >= 3 {
        let fill = with_alpha(ink, 0.16);
        for w in 0..curve.len() {
            let (a, b) = (curve[w], curve[(w + 1) % curve.len()]);
            draw_triangle(centre, a, b, fill);
        }
        for w in 0..curve.len() {
            let (a, b) = (curve[w], curve[(w + 1) % curve.len()]);
            draw_line(a.x, a.y, b.x, b.y, 1.75, ink);
        }
    } else if present.len() == 2 {
        let (a, b) = (present[0], present[1]);
        draw_line(a.x, a.y, b.x, b.y, 1.75, ink);
    }
    for (i, a) in vm.axes.iter().enumerate() {
        if let Some(v) = a.value {
            let at = point(i, v.clamp(0.0, 1.0));
            let lit = vm.lit == Some(i);
            draw_circle(at.x, at.y, if lit { 4.5 } else { 3.0 }, ink);
        }
    }

    // The labels, outside the rim.
    let size = p.size(TextSize::Xs);
    for (i, a) in vm.axes.iter().enumerate() {
        let at = point(i, LABEL_AT);
        let color = match (vm.lit == Some(i), a.value.is_some()) {
            (true, _) => ink,
            (false, true) => c.text_secondary,
            (false, false) => with_alpha(c.text_muted, 0.6),
        };
        let w = p.measure(&a.label, size).width + 4.0;
        let h = size * 1.4;
        p.text_in(
            &a.label,
            Rect::new(at.x - w * 0.5, at.y - h * 0.5, w, h),
            size,
            color,
            Align::Center,
        );
    }
}

/// A closed Catmull-Rom curve through `points`, as `steps` segments between
/// each pair. Fewer than three points come back as they are.
pub fn smooth_closed(points: &[Vec2], tension: f32, steps: usize) -> Vec<Vec2> {
    let m = points.len();
    if m < 3 {
        return points.to_vec();
    }
    let steps = steps.max(1);
    let mut out = Vec::with_capacity(m * steps);
    for i in 0..m {
        let p0 = points[(i + m - 1) % m];
        let p1 = points[i];
        let p2 = points[(i + 1) % m];
        let p3 = points[(i + 2) % m];
        let c1 = p1 + (p2 - p0) * tension;
        let c2 = p2 - (p3 - p1) * tension;
        for s in 0..steps {
            let t = s as f32 / steps as f32;
            let u = 1.0 - t;
            out.push(
                p1 * (u * u * u)
                    + c1 * (3.0 * u * u * t)
                    + c2 * (3.0 * u * t * t)
                    + p2 * (t * t * t),
            );
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_curve_passes_through_every_point() {
        let pts = [
            vec2(0.0, -1.0),
            vec2(1.0, 0.0),
            vec2(0.0, 1.0),
            vec2(-1.0, 0.0),
        ];
        let curve = smooth_closed(&pts, 0.3, 8);
        assert_eq!(curve.len(), 32);
        for (i, p) in pts.iter().enumerate() {
            assert!((curve[i * 8] - *p).length() < 1e-5);
        }
    }

    #[test]
    fn too_few_points_come_back_unsmoothed() {
        let pts = [vec2(0.0, 0.0), vec2(1.0, 1.0)];
        assert_eq!(smooth_closed(&pts, 0.3, 8), pts.to_vec());
    }
}
