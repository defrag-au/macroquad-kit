//! `TrendChart` — several series over one shared x axis on one y scale: lines, washed areas, stacked fills and columns, a reference series in ink, the stretch one series falls short of another shaded, x-bands behind, a legend with each series' latest figure, and a crosshair readout of every series at the pointer.
//!
//! The general-purpose sibling of [`crate::rate_chart`] and the price chart:
//! no market, no unix time. The x axis is whatever the host plots against — a
//! clock, a day, a count — given as an `f32` domain with the host's own tick
//! labels, and every y value is on **one** scale. Two measures of different
//! units are two charts stacked (small multiples), never a second axis.
//!
//! Each series says how it is drawn ([`TrendMark`]): a 2 pt line, an area (the
//! line over a wash of its own ink), a part of a stack (the parts piled up in
//! the order given, each its own fill under a hairline of its ink), columns
//! (stacked among themselves, a surface gap between parts), a reference —
//! what was asked for, a demand or a target — drawn as a line in the ink the
//! host gives it, over the data, or dots — discrete events, unjoined, over
//! everything. A point whose y is not finite is a gap: a line or area breaks
//! there, and the readout never lands on it. A [`TrendShortfall`] shades where one series
//! runs under another (met under demand), and a [`TrendBand`] marks a stretch of
//! the x axis behind everything (a night, a brownout).
//!
//! **Colour is the host's.** Every mark is drawn in the ink its series carries,
//! so a series keeps its colour whatever else is on the chart; text is always
//! in the theme's text tokens, never a series ink. The legend names every
//! series and band (with its latest figure, if asked), so identity never rests
//! on colour alone.
//!
//! **Stateless.** The readout follows the pointer while it is over the plot
//! ([`TrendReadout::Pointer`]), or sits where the host pins it
//! ([`TrendReadout::At`]) — a capture, a story — and the chart reports the x it
//! read. Stacked parts and shortfalls pair points by index, so the host gives
//! those series the same x samples.
//!
//! The pure half — [`nice_ticks`], [`trend_range`], [`nearest`], [`stack_tops`]
//! — is separate from the drawing, so a host tests its arithmetic without a
//! window.

use macroquad::prelude::*;
use ui_theme::TextSize;

use crate::painter::Painter;
// The exact discs: explicit imports shadow the prelude's.
use crate::shape::{draw_circle, fill_rounded};
use crate::theme::with_alpha;

/// How a series is drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TrendMark {
    /// A 2 pt line.
    Line,
    /// A 2 pt line over a wash of its ink down to the floor: one series whose
    /// size matters as well as its shape.
    Area,
    /// A part of a stack: piled on the stack parts before it, in the order
    /// given, as a fill under a hairline of its ink.
    Stack,
    /// Columns `width` x-units wide, from the floor, stacked on the column
    /// series before it with a surface gap between parts.
    Columns { width: f32 },
    /// What was asked for — a demand, a target — as a line over the data.
    Reference,
    /// A dot per point, unjoined, over everything: discrete events — a trade, a
    /// reading — where a line between two would invent the values in between.
    Dots,
}

impl TrendMark {
    /// How the legend and the readout key it: as it is drawn.
    fn key(self) -> Key {
        match self {
            Self::Line | Self::Reference => Key::Line,
            Self::Dots => Key::Dot,
            Self::Area | Self::Stack | Self::Columns { .. } => Key::Swatch,
        }
    }
}

/// The chart's measures, in points.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrendMetric {
    /// A line's weight.
    Line,
    /// A gridline's and the crosshair's weight.
    Hair,
    /// The surface gap between stacked columns.
    Gap,
    /// The widest a column is drawn, however much room it has.
    Column,
    /// A legend key's width.
    Key,
    /// Between legend entries, and between a key and its name.
    Spread,
    /// Room round the y labels and the axis labels.
    Room,
    /// The readout's padding.
    Pad,
    /// The readout's corner.
    Radius,
    /// The radius of the marker on each series at the readout.
    Marker,
    /// The fewest points between gridlines.
    GridStep,
    /// What a measured run is given over its measure, so a fit to it never
    /// cuts the run it measured.
    Slack,
}

impl TrendMetric {
    pub const fn points(self) -> f32 {
        match self {
            Self::Line => 2.0,
            Self::Hair => 1.0,
            Self::Gap => 2.0,
            Self::Column => 24.0,
            Self::Key => 14.0,
            Self::Spread => 12.0,
            Self::Room => 6.0,
            Self::Pad => 8.0,
            Self::Radius => 6.0,
            Self::Marker => 4.0,
            Self::GridStep => 28.0,
            Self::Slack => 3.0,
        }
    }
}

/// How strong a fill is, against its series' ink.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Wash {
    /// Under an area's line: a wash, never a block.
    Area,
    /// A stack's part: enough to tell the parts apart under their hairlines.
    Stack,
    /// A column: a small mark, so nearly its full ink.
    Column,
}

impl Wash {
    const fn alpha(self) -> f32 {
        match self {
            Self::Area => 0.12,
            Self::Stack => 0.34,
            Self::Column => 0.85,
        }
    }
}

/// One series: its name, its points (ascending x), its ink and how it is
/// drawn.
#[derive(Clone, Copy, Debug)]
pub struct TrendSeries<'a> {
    pub name: &'a str,
    pub points: &'a [[f32; 2]],
    pub ink: Color,
    pub mark: TrendMark,
}

/// A stretch of the x axis marked behind everything, the plot's full height.
/// Bands of one name share one legend entry.
#[derive(Clone, Copy, Debug)]
pub struct TrendBand<'a> {
    pub name: &'a str,
    pub from: f32,
    pub to: f32,
    /// Already faded by the host: a band is ground, not data.
    pub fill: Color,
}

/// Where series `under` runs below series `over`, the gap between them filled.
/// The two are paired point by point.
#[derive(Clone, Copy, Debug)]
pub struct TrendShortfall<'a> {
    pub name: &'a str,
    pub under: usize,
    pub over: usize,
    /// Already faded by the host.
    pub fill: Color,
}

/// The y scale.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TrendRange {
    /// From zero to a clean figure over the highest the data reaches.
    FromZero,
    /// Exactly this, low to high: a share's 0 to 1.
    Span(f32, f32),
}

/// What the legend shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrendLegend {
    /// Each series' name and its latest figure; each band's name.
    Latest,
    /// Names alone.
    Names,
    /// None: a single series, which the host's title names.
    Hidden,
}

/// Where the readout is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TrendReadout {
    /// At the pointer, while it is over the plot.
    Pointer,
    /// Pinned at this x.
    At(f32),
    /// None.
    Hidden,
}

/// A label on the x axis, at `x`.
#[derive(Clone, Copy, Debug)]
pub struct TrendTick<'a> {
    pub x: f32,
    pub label: &'a str,
}

/// What the chart draws.
#[derive(Clone, Copy, Debug)]
pub struct TrendChartVm<'a> {
    /// The x axis's left and right edges.
    pub x: (f32, f32),
    pub range: TrendRange,
    pub series: &'a [TrendSeries<'a>],
    pub bands: &'a [TrendBand<'a>],
    pub shortfalls: &'a [TrendShortfall<'a>],
    /// The x axis's labels, the host's own. Those that would touch the one
    /// before are left out.
    pub ticks: &'a [TrendTick<'a>],
    /// A y value as the legend and the readout write it.
    pub figure: fn(f32) -> String,
    /// A gridline's value as the y axis writes it: clean steps rarely want
    /// the decimals a reading does.
    pub axis: fn(f32) -> String,
    /// An x value as the readout's heading writes it.
    pub place: fn(f32) -> String,
    pub legend: TrendLegend,
    pub readout: TrendReadout,
}

/// What the chart drew: where its plot went, and the x the readout read.
#[derive(Clone, Copy, Debug)]
pub struct TrendResponse {
    pub plot: Rect,
    pub read: Option<f32>,
}

/// Clean gridline values from `lo` to `hi`: steps of 1, 2, 2.5 or 5 times a
/// power of ten, no more than `most` of them, the last at or over `hi`.
pub fn nice_ticks(lo: f32, hi: f32, most: usize) -> Vec<f32> {
    if hi.is_nan() || lo.is_nan() || hi <= lo || most < 2 {
        return vec![lo, hi];
    }
    let rough = (hi - lo) / (most - 1) as f32;
    let power = 10f32.powf(rough.log10().floor());
    let step = [1.0, 2.0, 2.5, 5.0, 10.0]
        .into_iter()
        .map(|m| m * power)
        .find(|s| (((hi - lo) / s).ceil() as usize) < most)
        .unwrap_or(power * 10.0);
    let first = (lo / step).floor() * step;
    let count = ((hi - first) / step - 1e-4).ceil().max(1.0) as usize;
    (0..=count).map(|k| first + step * k as f32).collect()
}

/// Each stack part's tops: the parts piled in order, point by point. Parts of
/// different lengths pile as far as the shortest.
pub fn stack_tops(parts: &[&[[f32; 2]]]) -> Vec<Vec<[f32; 2]>> {
    let n = parts.iter().map(|p| p.len()).min().unwrap_or(0);
    let mut floor = vec![0.0f32; n];
    parts
        .iter()
        .map(|part| {
            (0..n)
                .map(|k| {
                    floor[k] += part[k][1].max(0.0);
                    [part[k][0], floor[k]]
                })
                .collect()
        })
        .collect()
}

/// The stack tops of every [`TrendMark::Stack`] series, and of every
/// [`TrendMark::Columns`] series, each by its index in `series`.
fn piles(series: &[TrendSeries]) -> Vec<Option<Vec<[f32; 2]>>> {
    let mut out: Vec<Option<Vec<[f32; 2]>>> = vec![None; series.len()];
    for columns in [false, true] {
        let members: Vec<usize> = (0..series.len())
            .filter(|k| match series[*k].mark {
                TrendMark::Stack => !columns,
                TrendMark::Columns { .. } => columns,
                _ => false,
            })
            .collect();
        let parts: Vec<&[[f32; 2]]> = members.iter().map(|k| series[*k].points).collect();
        for (k, tops) in members.into_iter().zip(stack_tops(&parts)) {
            out[k] = Some(tops);
        }
    }
    out
}

/// The y range drawn: the range asked for, or zero to the clean figure over
/// the highest any series reaches (a stack at its top). Nothing to draw is
/// zero to one.
pub fn trend_range(vm: &TrendChartVm) -> (f32, f32) {
    match vm.range {
        TrendRange::Span(lo, hi) if hi > lo => (lo, hi),
        TrendRange::Span(lo, _) => (lo, lo + 1.0),
        TrendRange::FromZero => {
            let piles = piles(vm.series);
            let peak = vm
                .series
                .iter()
                .zip(&piles)
                .flat_map(|(s, pile)| {
                    let points: &[[f32; 2]] = pile.as_deref().unwrap_or(s.points);
                    points
                        .iter()
                        .filter(|p| p[0] >= vm.x.0 && p[0] <= vm.x.1)
                        .map(|p| p[1])
                        .collect::<Vec<_>>()
                })
                .fold(0.0f32, f32::max);
            if peak <= 0.0 {
                (0.0, 1.0)
            } else {
                let ticks = nice_ticks(0.0, peak, 5);
                (0.0, *ticks.last().unwrap_or(&peak))
            }
        }
    }
}

/// The point of `points` nearest `x` along the axis. A point without a value (a
/// gap) is never the nearest.
pub fn nearest(points: &[[f32; 2]], x: f32) -> Option<[f32; 2]> {
    points
        .iter()
        .filter(|p| p[1].is_finite())
        .min_by(|a, b| (a[0] - x).abs().total_cmp(&(b[0] - x).abs()))
        .copied()
}

/// One entry of the legend: its key and its words.
struct Entry {
    key: Key,
    ink: Color,
    name: String,
    figure: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Key {
    Line,
    Swatch,
    Dot,
}

impl Key {
    /// The key, `w` wide, centred on `mid` from `x`.
    fn draw(self, x: f32, mid: f32, w: f32, ink: Color) {
        match self {
            Key::Line => draw_line(x, mid, x + w, mid, TrendMetric::Line.points(), ink),
            Key::Swatch => fill_rounded(Rect::new(x + 2.0, mid - 4.0, w - 4.0, 8.0), 2.0, ink),
            Key::Dot => draw_circle(x + w * 0.5, mid, TrendMetric::Marker.points(), ink),
        }
    }
}

fn entries(vm: &TrendChartVm) -> Vec<Entry> {
    let mut out = Vec::new();
    if vm.legend == TrendLegend::Hidden {
        return out;
    }
    for s in vm.series {
        let figure = match vm.legend {
            TrendLegend::Latest => s
                .points
                .iter()
                .rev()
                .find(|p| p[0] <= vm.x.1 && p[1].is_finite())
                .map(|p| (vm.figure)(p[1])),
            _ => None,
        };
        out.push(Entry {
            key: s.mark.key(),
            ink: s.ink,
            name: s.name.to_string(),
            figure,
        });
    }
    let mut named: Vec<&str> = Vec::new();
    for b in vm.bands {
        let shown = b.to > vm.x.0 && b.from < vm.x.1;
        if shown && !named.contains(&b.name) {
            named.push(b.name);
            out.push(Entry {
                key: Key::Swatch,
                ink: b.fill,
                name: b.name.to_string(),
                figure: None,
            });
        }
    }
    for f in vm.shortfalls {
        out.push(Entry {
            key: Key::Swatch,
            ink: f.fill,
            name: f.name.to_string(),
            figure: None,
        });
    }
    out
}

/// The legend's entries laid in rows across `width`: each entry's x offset
/// and width, row by row.
fn legend_rows(p: &Painter, entries: &[Entry], width: f32) -> Vec<Vec<(usize, f32, f32)>> {
    let size = p.size(TextSize::Sm);
    let spread = TrendMetric::Spread.points();
    let mut rows: Vec<Vec<(usize, f32, f32)>> = Vec::new();
    let mut x = 0.0;
    for (k, e) in entries.iter().enumerate() {
        let mut w = TrendMetric::Key.points() + spread * 0.5 + p.measure_body(&e.name, size).width;
        if let Some(fig) = &e.figure {
            w += spread * 0.4 + p.measure_mono(fig, size).width;
        }
        let w = (w + TrendMetric::Slack.points()).min(width);
        if rows.is_empty() || (x > 0.0 && x + w > width) {
            rows.push(Vec::new());
            x = 0.0;
        }
        if let Some(row) = rows.last_mut() {
            row.push((k, x, w));
        }
        x += w + spread;
    }
    rows
}

/// A line of the legend's height.
fn legend_line(p: &Painter) -> f32 {
    p.size(TextSize::Sm) + TrendMetric::Room.points()
}

/// How tall the legend is across `width`, and the least height a chart needs
/// to show its plot as well: what a host lays its charts out by.
pub fn trend_legend_height(p: &Painter, vm: &TrendChartVm, width: f32) -> f32 {
    let entries = entries(vm);
    if entries.is_empty() {
        return 0.0;
    }
    legend_rows(p, &entries, width).len() as f32 * legend_line(p) + TrendMetric::Room.points()
}

/// Draw the chart in `rect`: the legend across the top, the y labels down the
/// left, the x labels along the foot, the plot in what is left.
pub fn trend_chart(p: &Painter, vm: &TrendChartVm, rect: Rect) -> TrendResponse {
    let c = p.theme.color;
    let tick_size = p.size(TextSize::Xs);
    let room = TrendMetric::Room.points();

    // The legend.
    let legend = entries(vm);
    let rows = if legend.is_empty() {
        Vec::new()
    } else {
        legend_rows(p, &legend, rect.w)
    };
    let legend_h = trend_legend_height(p, vm, rect.w);
    let key_size = p.size(TextSize::Sm);
    for (r, row) in rows.iter().enumerate() {
        let mid = rect.y + legend_line(p) * (r as f32 + 0.5);
        for (k, x, w) in row {
            let e = &legend[*k];
            let x = rect.x + x;
            let key = TrendMetric::Key.points();
            e.key.draw(x, mid, key, e.ink);
            let tx = x + key + TrendMetric::Spread.points() * 0.5;
            let name_room = (x + w - tx).max(0.0);
            let figure_w = e.figure.as_ref().map_or(0.0, |f| {
                p.measure_mono(f, key_size).width + TrendMetric::Spread.points() * 0.4
            });
            let name = p.fit_body(&e.name, key_size, (name_room - figure_w).max(0.0));
            p.body_mid(&name, tx, mid, key_size, c.text_secondary);
            if let Some(fig) = &e.figure {
                let nx =
                    tx + p.measure_body(&name, key_size).width + TrendMetric::Spread.points() * 0.4;
                p.mono_mid(fig, nx, mid, key_size, c.text_primary);
            }
        }
    }

    // The y scale and its labels: the gutter is the widest label's.
    let (lo, hi) = trend_range(vm);
    let axis_h = tick_size + room * 1.5;
    let plot_top = rect.y + legend_h + tick_size * 0.5;
    let plot_h = (rect.bottom() - axis_h - plot_top).max(1.0);
    let most = ((plot_h / TrendMetric::GridStep.points()) as usize + 1).clamp(2, 6);
    let grid: Vec<f32> = match vm.range {
        TrendRange::FromZero => nice_ticks(lo, hi, most),
        TrendRange::Span(..) => nice_ticks(lo, hi, most)
            .into_iter()
            .filter(|v| *v >= lo - 1e-4 && *v <= hi + 1e-4)
            .collect(),
    };
    let labels: Vec<String> = grid.iter().map(|v| (vm.axis)(*v)).collect();
    let gutter = labels
        .iter()
        .map(|l| p.measure_mono(l, tick_size).width)
        .fold(0.0f32, f32::max)
        + room;
    let plot = Rect::new(
        rect.x + gutter,
        plot_top,
        (rect.w - gutter).max(1.0),
        plot_h,
    );
    let span = (vm.x.1 - vm.x.0).max(1e-6);
    let x_of = |x: f32| plot.x + plot.w * ((x - vm.x.0) / span).clamp(0.0, 1.0);
    let y_of = |y: f32| plot.bottom() - plot.h * ((y - lo) / (hi - lo)).clamp(0.0, 1.0);
    let inside = |x: f32| x >= vm.x.0 - 1e-6 && x <= vm.x.1 + 1e-6;

    // Bands, behind everything.
    for b in vm.bands {
        if b.to <= vm.x.0 || b.from >= vm.x.1 {
            continue;
        }
        let (x0, x1) = (x_of(b.from), x_of(b.to));
        draw_rectangle(x0, plot.y, (x1 - x0).max(1.0), plot.h, b.fill);
    }

    // Gridlines and their labels.
    let grid_ink = with_alpha(c.border, 0.7);
    let mut last_label = f32::INFINITY;
    for (v, label) in grid.iter().zip(&labels) {
        let y = y_of(*v).round() + 0.5;
        draw_line(
            plot.x,
            y,
            plot.right(),
            y,
            TrendMetric::Hair.points(),
            grid_ink,
        );
        if last_label - y >= tick_size + 2.0 {
            let w = p.measure_mono(label, tick_size).width;
            p.mono_mid(label, plot.x - room - w, y, tick_size, c.text_muted);
            last_label = y;
        }
    }

    // The x labels, those that fit.
    let mut right_of_last = f32::NEG_INFINITY;
    for t in vm.ticks {
        if !inside(t.x) {
            continue;
        }
        let w = p.measure_mono(t.label, tick_size).width;
        let x = (x_of(t.x) - w * 0.5).clamp(rect.x, rect.right() - w);
        if x < right_of_last + room {
            continue;
        }
        let tick_x = x_of(t.x).round() + 0.5;
        draw_line(
            tick_x,
            plot.bottom(),
            tick_x,
            plot.bottom() + room * 0.6,
            TrendMetric::Hair.points(),
            grid_ink,
        );
        p.mono_mid(
            t.label,
            x,
            plot.bottom() + room + tick_size * 0.5,
            tick_size,
            c.text_muted,
        );
        right_of_last = x + w;
    }

    let piles = piles(vm.series);
    let at = |k: usize| -> Vec<[f32; 2]> {
        let s = &vm.series[k];
        piles[k].clone().unwrap_or_else(|| s.points.to_vec())
    };

    // Shortfalls: the gap where one runs under the other.
    for f in vm.shortfalls {
        let (Some(under), Some(over)) = (vm.series.get(f.under), vm.series.get(f.over)) else {
            continue;
        };
        let (under, over) = (under.points, over.points);
        let n = under.len().min(over.len());
        for k in 1..n {
            let (a0, a1) = (under[k - 1], under[k]);
            let (b0, b1) = (over[k - 1], over[k]);
            if !(inside(a0[0]) || inside(a1[0])) {
                continue;
            }
            let (g0, g1) = (b0[1] - a0[1], b1[1] - a1[1]);
            if g0 <= 0.0 && g1 <= 0.0 {
                continue;
            }
            // Clip the segment to where the gap is open.
            let (mut t0, mut t1) = (0.0f32, 1.0f32);
            if g0 < 0.0 {
                t0 = g0 / (g0 - g1);
            } else if g1 < 0.0 {
                t1 = g0 / (g0 - g1);
            }
            let lerp = |p0: [f32; 2], p1: [f32; 2], t: f32| {
                [p0[0] + (p1[0] - p0[0]) * t, p0[1] + (p1[1] - p0[1]) * t]
            };
            let (ua, ub) = (lerp(a0, a1, t0), lerp(a0, a1, t1));
            let (oa, ob) = (lerp(b0, b1, t0), lerp(b0, b1, t1));
            quad(
                vec2(x_of(ua[0]), y_of(ua[1])),
                vec2(x_of(ub[0]), y_of(ub[1])),
                vec2(x_of(ob[0]), y_of(ob[1])),
                vec2(x_of(oa[0]), y_of(oa[1])),
                f.fill,
            );
        }
    }

    // Stacks: each part from the one under it to its top.
    let mut floor_of: Vec<[f32; 2]> = Vec::new();
    for (k, s) in vm.series.iter().enumerate() {
        if s.mark != TrendMark::Stack {
            continue;
        }
        let tops = at(k);
        let base: Vec<[f32; 2]> = if floor_of.len() == tops.len() {
            floor_of.clone()
        } else {
            tops.iter().map(|p| [p[0], 0.0]).collect()
        };
        let fill = with_alpha(s.ink, s.ink.a * Wash::Stack.alpha());
        for i in 1..tops.len() {
            if !(inside(tops[i - 1][0]) || inside(tops[i][0])) {
                continue;
            }
            quad(
                vec2(x_of(base[i - 1][0]), y_of(base[i - 1][1])),
                vec2(x_of(base[i][0]), y_of(base[i][1])),
                vec2(x_of(tops[i][0]), y_of(tops[i][1])),
                vec2(x_of(tops[i - 1][0]), y_of(tops[i - 1][1])),
                fill,
            );
        }
        polyline(
            &tops,
            &x_of,
            &y_of,
            &inside,
            TrendMetric::Hair.points() * 1.5,
            s.ink,
        );
        floor_of = tops;
    }

    // Columns, piled, a surface gap between parts.
    for (k, s) in vm.series.iter().enumerate() {
        let TrendMark::Columns { width } = s.mark else {
            continue;
        };
        let tops = at(k);
        let w = (plot.w * width / span * 0.8).clamp(1.0, TrendMetric::Column.points());
        let fill = with_alpha(s.ink, s.ink.a * Wash::Column.alpha());
        for (top, own) in tops.iter().zip(s.points) {
            if !inside(top[0]) || own[1] <= 0.0 {
                continue;
            }
            let (y_top, y_base) = (y_of(top[1]), y_of(top[1] - own[1]));
            let h = (y_base - y_top - TrendMetric::Gap.points()).max(1.0);
            draw_rectangle(x_of(top[0]) - w * 0.5, y_base - h, w, h, fill);
        }
    }

    // Areas: a wash, then the line.
    for s in vm.series.iter().filter(|s| s.mark == TrendMark::Area) {
        let fill = with_alpha(s.ink, s.ink.a * Wash::Area.alpha());
        for pair in s.points.windows(2) {
            if !(inside(pair[0][0]) || inside(pair[1][0]))
                || !(pair[0][1].is_finite() && pair[1][1].is_finite())
            {
                continue;
            }
            let (a, b) = (pair[0], pair[1]);
            quad(
                vec2(x_of(a[0]), y_of(lo)),
                vec2(x_of(b[0]), y_of(lo)),
                vec2(x_of(b[0]), y_of(b[1])),
                vec2(x_of(a[0]), y_of(a[1])),
                fill,
            );
        }
        polyline(
            s.points,
            &x_of,
            &y_of,
            &inside,
            TrendMetric::Line.points(),
            s.ink,
        );
    }
    // Lines, then references over all of them.
    for mark in [TrendMark::Line, TrendMark::Reference] {
        for s in vm.series.iter().filter(|s| s.mark == mark) {
            polyline(
                s.points,
                &x_of,
                &y_of,
                &inside,
                TrendMetric::Line.points(),
                s.ink,
            );
        }
    }
    // Dots over everything, each ringed in the surface so a crowd stays countable.
    for s in vm.series.iter().filter(|s| s.mark == TrendMark::Dots) {
        let marker = TrendMetric::Marker.points();
        for pt in s
            .points
            .iter()
            .filter(|pt| inside(pt[0]) && pt[1].is_finite())
        {
            let (x, y) = (x_of(pt[0]), y_of(pt[1]));
            draw_circle(x, y, marker + TrendMetric::Gap.points(), c.bg_secondary);
            draw_circle(x, y, marker, s.ink);
        }
    }
    // The floor.
    draw_line(
        plot.x,
        plot.bottom(),
        plot.right(),
        plot.bottom(),
        TrendMetric::Hair.points(),
        with_alpha(c.text_muted, 0.5),
    );

    // The readout.
    let pointer = match vm.readout {
        TrendReadout::Pointer => {
            let at = Vec2::from(mouse_position());
            plot.contains(at)
                .then(|| vm.x.0 + (at.x - plot.x) / plot.w * span)
        }
        TrendReadout::At(x) => inside(x).then_some(x),
        TrendReadout::Hidden => None,
    };
    let read = pointer.and_then(|x| {
        let lead = vm.series.iter().find(|s| !s.points.is_empty())?;
        nearest(lead.points, x).map(|p| p[0])
    });
    if let Some(x) = read {
        readout(p, vm, plot, x, &x_of, &y_of, &piles);
    }
    TrendResponse { plot, read }
}

/// The crosshair at `x`, a marker on each series there, and a card listing
/// every series' value: values lead, names follow.
fn readout(
    p: &Painter,
    vm: &TrendChartVm,
    plot: Rect,
    x: f32,
    x_of: &dyn Fn(f32) -> f32,
    y_of: &dyn Fn(f32) -> f32,
    piles: &[Option<Vec<[f32; 2]>>],
) {
    let c = p.theme.color;
    let px = x_of(x).round() + 0.5;
    draw_line(
        px,
        plot.y,
        px,
        plot.bottom(),
        TrendMetric::Hair.points(),
        with_alpha(c.text_secondary, 0.6),
    );
    let size = p.size(TextSize::Sm);
    let pad = TrendMetric::Pad.points();
    let mut rows: Vec<(Color, Key, String, String)> = Vec::new();
    for (k, s) in vm.series.iter().enumerate() {
        let Some(own) = nearest(s.points, x) else {
            continue;
        };
        let marked = piles[k]
            .as_deref()
            .and_then(|t| nearest(t, x))
            .unwrap_or(own);
        if !matches!(s.mark, TrendMark::Columns { .. }) {
            let at = vec2(x_of(marked[0]), y_of(marked[1]));
            draw_circle(
                at.x,
                at.y,
                TrendMetric::Marker.points() + 2.0,
                c.bg_secondary,
            );
            draw_circle(at.x, at.y, TrendMetric::Marker.points(), s.ink);
        }
        rows.push((s.ink, s.mark.key(), (vm.figure)(own[1]), s.name.to_string()));
    }
    let heading = (vm.place)(x);
    let line = size + TrendMetric::Room.points();
    let value_w = rows
        .iter()
        .map(|r| p.measure_mono(&r.2, size).width)
        .fold(0.0f32, f32::max);
    let name_w = rows
        .iter()
        .map(|r| p.measure_body(&r.3, size).width)
        .fold(0.0f32, f32::max)
        + TrendMetric::Slack.points();
    let key = TrendMetric::Key.points();
    let spread = TrendMetric::Spread.points();
    let w = (key + spread * 0.5 + value_w + spread * 0.6 + name_w)
        .max(p.measure_body(&heading, size).width)
        + pad * 2.0;
    let h = line * (rows.len() as f32 + 1.0) + pad * 2.0 - TrendMetric::Room.points();
    let w = w.min(plot.w);
    let left = if px + spread + w <= plot.right() {
        px + spread
    } else {
        (px - spread - w).max(plot.x)
    };
    let card = Rect::new(left, plot.y + pad * 0.5, w, h.min(plot.h));
    fill_rounded(
        card,
        TrendMetric::Radius.points(),
        with_alpha(c.bg_primary, 0.94),
    );
    crate::shape::stroke_rounded(
        card,
        TrendMetric::Radius.points(),
        TrendMetric::Hair.points(),
        c.border,
    );
    let mut mid = card.y + pad + line * 0.5 - TrendMetric::Room.points() * 0.5;
    p.body_mid(
        &p.fit_body(&heading, size, card.w - pad * 2.0),
        card.x + pad,
        mid,
        size,
        c.text_secondary,
    );
    for (ink, k, value, name) in rows {
        mid += line;
        if mid > card.bottom() {
            break;
        }
        let x0 = card.x + pad;
        k.draw(x0, mid, key, ink);
        let vx = x0 + key + spread * 0.5;
        p.mono_mid(&value, vx, mid, size, c.text_primary);
        let nx = vx + value_w + spread * 0.6;
        let name = p.fit_body(&name, size, (card.right() - pad - nx).max(0.0));
        p.body_mid(&name, nx, mid, size, c.text_secondary);
    }
}

/// A filled quadrilateral, corners in order.
fn quad(a: Vec2, b: Vec2, c: Vec2, d: Vec2, color: Color) {
    draw_triangle(a, b, c, color);
    draw_triangle(a, c, d, color);
}

/// A line through `points`, the segments with an end inside the axis.
fn polyline(
    points: &[[f32; 2]],
    x_of: &dyn Fn(f32) -> f32,
    y_of: &dyn Fn(f32) -> f32,
    inside: &dyn Fn(f32) -> bool,
    weight: f32,
    ink: Color,
) {
    for pair in points.windows(2) {
        // A point without a value breaks the line: no segment reaches it.
        if !(inside(pair[0][0]) || inside(pair[1][0]))
            || !(pair[0][1].is_finite() && pair[1][1].is_finite())
        {
            continue;
        }
        let (a, b) = (pair[0], pair[1]);
        draw_line(x_of(a[0]), y_of(a[1]), x_of(b[0]), y_of(b[1]), weight, ink);
    }
    // A joint where two segments meet, so a 2 pt line does not crack at a turn.
    for p in points.iter().skip(1).take(points.len().saturating_sub(2)) {
        if inside(p[0]) && p[1].is_finite() {
            draw_circle(x_of(p[0]), y_of(p[1]), weight * 0.5, ink);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_gap_is_never_the_nearest_point() {
        let points = [[0.0, 1.0], [1.0, f32::NAN], [3.0, 2.0]];
        assert_eq!(nearest(&points, 1.1), Some([0.0, 1.0]));
        assert_eq!(nearest(&points, 2.5), Some([3.0, 2.0]));
        assert_eq!(nearest(&[[0.0, f32::NAN]], 0.0), None);
    }

    #[test]
    fn ticks_are_clean_steps_that_reach_the_top() {
        assert_eq!(nice_ticks(0.0, 37.0, 5), vec![0.0, 10.0, 20.0, 30.0, 40.0]);
        assert_eq!(nice_ticks(0.0, 1.0, 5), vec![0.0, 0.25, 0.5, 0.75, 1.0]);
        let t = nice_ticks(0.0, 412.0, 6);
        assert!(t.len() <= 6, "{t:?}");
        assert!(*t.last().unwrap() >= 412.0, "{t:?}");
        assert_eq!(t[0], 0.0);
        assert_eq!(nice_ticks(3.0, 3.0, 5), vec![3.0, 3.0], "no span: the ends");
    }

    #[test]
    fn stack_parts_pile_point_by_point_and_stop_at_the_shortest() {
        let a = [[0.0, 1.0], [1.0, 2.0], [2.0, 3.0]];
        let b = [[0.0, 4.0], [1.0, 4.0]];
        let tops = stack_tops(&[&a, &b]);
        assert_eq!(tops[0], vec![[0.0, 1.0], [1.0, 2.0]]);
        assert_eq!(tops[1], vec![[0.0, 5.0], [1.0, 6.0]]);
    }

    fn vm<'a>(series: &'a [TrendSeries<'a>]) -> TrendChartVm<'a> {
        TrendChartVm {
            x: (0.0, 10.0),
            range: TrendRange::FromZero,
            series,
            bands: &[],
            shortfalls: &[],
            ticks: &[],
            figure: |v| format!("{v}"),
            axis: |v| format!("{v}"),
            place: |x| format!("{x}"),
            legend: TrendLegend::Latest,
            readout: TrendReadout::Hidden,
        }
    }

    #[test]
    fn the_range_reaches_the_top_of_a_stack_and_ignores_what_is_off_the_axis() {
        let a = [[0.0, 10.0], [5.0, 20.0], [20.0, 900.0]];
        let b = [[0.0, 15.0], [5.0, 18.0], [20.0, 900.0]];
        let series = [
            TrendSeries {
                name: "a",
                points: &a,
                ink: WHITE,
                mark: TrendMark::Stack,
            },
            TrendSeries {
                name: "b",
                points: &b,
                ink: WHITE,
                mark: TrendMark::Stack,
            },
        ];
        assert_eq!(
            trend_range(&vm(&series)),
            (0.0, 40.0),
            "the pile's 38, not a part's, nor x = 20"
        );
        let empty: [TrendSeries; 0] = [];
        assert_eq!(trend_range(&vm(&empty)), (0.0, 1.0));
        let mut spanned = vm(&series);
        spanned.range = TrendRange::Span(0.0, 1.0);
        assert_eq!(trend_range(&spanned), (0.0, 1.0));
    }

    #[test]
    fn the_nearest_point_is_by_x() {
        let a = [[0.0, 1.0], [4.0, 2.0], [9.0, 3.0]];
        assert_eq!(nearest(&a, 6.0), Some([4.0, 2.0]));
        assert_eq!(nearest(&a, 7.0), Some([9.0, 3.0]));
        assert_eq!(nearest(&[], 1.0), None);
    }

    #[test]
    fn bands_of_one_name_take_one_legend_entry_and_a_hidden_legend_none() {
        let a = [[0.0, 1.0]];
        let series = [TrendSeries {
            name: "a",
            points: &a,
            ink: WHITE,
            mark: TrendMark::Line,
        }];
        let bands = [
            TrendBand {
                name: "shed",
                from: 1.0,
                to: 2.0,
                fill: WHITE,
            },
            TrendBand {
                name: "shed",
                from: 4.0,
                to: 5.0,
                fill: WHITE,
            },
            TrendBand {
                name: "dark",
                from: 40.0,
                to: 50.0,
                fill: WHITE,
            },
        ];
        let mut v = vm(&series);
        v.bands = &bands;
        let names: Vec<String> = entries(&v).into_iter().map(|e| e.name).collect();
        assert_eq!(
            names,
            vec!["a", "shed"],
            "one shed entry; the dark is off the axis"
        );
        v.legend = TrendLegend::Hidden;
        assert!(entries(&v).is_empty());
    }
}
