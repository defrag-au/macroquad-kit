//! Stories for `trend_chart`, the general series chart: at a phone's width and
//! a desk's, each mark it draws on one page — a stack of parts under a
//! reference with bands behind it, an area that falls short of a reference
//! with the gap shaded, and piled columns — the readout pinned on the first so
//! a capture shows it.
//!
//! The figures are a **fixture**, computed rather than typed in: a three-day
//! power curve for a small town (a boiler, wind that comes and goes, a solar
//! rack by day) against a load that peaks at dusk, so the shapes are the ones a
//! game's report hands over. They are not any sim's numbers.

use macroquad::prelude::*;
use macroquad_widgets::{
    Align, Painter, TextSize, TrendBand, TrendChartVm, TrendLegend, TrendMark, TrendRange,
    TrendReadout, TrendSeries, TrendShortfall, TrendTick, trend_chart,
};

use crate::text_stories::Width;

/// The fixture's inks: the three categorical slots, validated on a dark
/// ground, and the reference's ink.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ink {
    First,
    Second,
    Third,
    Reference,
    Band,
    Gap,
}

impl Ink {
    fn colour(self) -> Color {
        match self {
            Self::First => Color::from_hex(0x1E9BA6),
            Self::Second => Color::from_hex(0xB0863C),
            Self::Third => Color::from_hex(0x8C82D2),
            Self::Reference => Color::from_hex(0xEDE6DA),
            Self::Band => Color::from_rgba(217, 200, 168, 26),
            Self::Gap => Color::from_rgba(217, 200, 168, 56),
        }
    }
}

/// The fixture's samples: a reading every hour for three days.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fixture {
    Hours,
}

impl Fixture {
    const fn count(self) -> usize {
        match self {
            Self::Hours => 72,
        }
    }
}

/// A computed town: per hour, the boiler, wind, solar, the load asked for,
/// and what was served.
struct Town {
    boiler: Vec<[f32; 2]>,
    wind: Vec<[f32; 2]>,
    solar: Vec<[f32; 2]>,
    load: Vec<[f32; 2]>,
    served: Vec<[f32; 2]>,
    landed: Vec<[f32; 2]>,
    fitted: Vec<[f32; 2]>,
    shed: Vec<(f32, f32)>,
}

impl Town {
    fn new() -> Self {
        let mut t = Self {
            boiler: Vec::new(),
            wind: Vec::new(),
            solar: Vec::new(),
            load: Vec::new(),
            served: Vec::new(),
            landed: Vec::new(),
            fitted: Vec::new(),
            shed: Vec::new(),
        };
        for h in 0..Fixture::Hours.count() {
            let x = h as f32;
            let hour = x % 24.0;
            let sun = ((hour - 6.0) / 12.0 * std::f32::consts::PI).sin().max(0.0);
            let wind = (0.5 + 0.5 * (x * 0.21).sin() * (x * 0.07).cos()).max(0.0) * 9.0;
            let boiler = 12.0;
            let solar = sun * 10.0;
            let dusk = (-(hour - 19.0).powi(2) / 8.0).exp();
            let load = 16.0 + 10.0 * dusk + 2.0 * sun + x * 0.05;
            let made = boiler + wind + solar;
            t.boiler.push([x, boiler]);
            t.wind.push([x, wind]);
            t.solar.push([x, solar]);
            t.load.push([x, load]);
            t.served.push([x, load.min(made)]);
            if made < load {
                t.shed.push((x - 0.5, x + 0.5));
            }
            if h % 6 == 0 {
                let d = x / 6.0;
                t.landed.push([x, 2.0 + (d * 1.3).sin().abs() * 3.0]);
                t.fitted.push([x, 1.0 + (d * 0.9).cos().abs() * 2.0]);
            }
        }
        t
    }
}

pub struct ChartStory {
    width: Width,
    town: Town,
}

impl ChartStory {
    pub fn new(width: Width) -> Self {
        Self {
            width,
            town: Town::new(),
        }
    }

    pub fn canvas(&self) -> Vec2 {
        let h = match self.width {
            Width::Phone => 844.0,
            Width::Desk => 640.0,
        };
        vec2(self.width.points(), h)
    }

    pub fn draw(&mut self, p: &Painter, area: Rect) {
        let canvas = self.canvas();
        let area = Rect::new(area.x, area.y, canvas.x.min(area.w), canvas.y.min(area.h));
        let t = &self.town;
        let ticks: Vec<TrendTick> = [0.0, 12.0, 24.0, 36.0, 48.0, 60.0, 71.0]
            .iter()
            .zip(["D1", "12:00", "D2", "12:00", "D3", "12:00", "now"])
            .map(|(x, label)| TrendTick { x: *x, label })
            .collect();
        let bands: Vec<TrendBand> = t
            .shed
            .iter()
            .map(|(from, to)| TrendBand {
                name: "loads shed",
                from: *from,
                to: *to,
                fill: Ink::Band.colour(),
            })
            .collect();
        let stack = [
            TrendSeries {
                name: "Boiler",
                points: &t.boiler,
                ink: Ink::Third.colour(),
                mark: TrendMark::Stack,
            },
            TrendSeries {
                name: "Solar",
                points: &t.solar,
                ink: Ink::Second.colour(),
                mark: TrendMark::Stack,
            },
            TrendSeries {
                name: "Wind",
                points: &t.wind,
                ink: Ink::First.colour(),
                mark: TrendMark::Stack,
            },
            TrendSeries {
                name: "Load",
                points: &t.load,
                ink: Ink::Reference.colour(),
                mark: TrendMark::Reference,
            },
        ];
        let served = [
            TrendSeries {
                name: "Served",
                points: &t.served,
                ink: Ink::First.colour(),
                mark: TrendMark::Area,
            },
            TrendSeries {
                name: "Asked",
                points: &t.load,
                ink: Ink::Reference.colour(),
                mark: TrendMark::Reference,
            },
        ];
        let short = [TrendShortfall {
            name: "short",
            under: 0,
            over: 1,
            fill: Ink::Gap.colour(),
        }];
        let columns = [
            TrendSeries {
                name: "Landed",
                points: &t.landed,
                ink: Ink::First.colour(),
                mark: TrendMark::Columns { width: 6.0 },
            },
            TrendSeries {
                name: "Fitted",
                points: &t.fitted,
                ink: Ink::Second.colour(),
                mark: TrendMark::Columns { width: 6.0 },
            },
        ];
        let figure: fn(f32) -> String = |v| format!("{v:.0}");
        let place: fn(f32) -> String =
            |x| format!("day {} · {:02}:00", (x / 24.0) as u32 + 1, x as u32 % 24);
        let charts = [
            (
                "Power by source, against the load",
                TrendChartVm {
                    x: (0.0, 71.0),
                    range: TrendRange::FromZero,
                    series: &stack,
                    bands: &bands,
                    shortfalls: &[],
                    ticks: &ticks,
                    figure,
                    axis: figure,
                    place,
                    legend: TrendLegend::Latest,
                    readout: TrendReadout::At(43.0),
                },
                0.42,
            ),
            (
                "Load served, against what was asked",
                TrendChartVm {
                    x: (0.0, 71.0),
                    range: TrendRange::FromZero,
                    series: &served,
                    bands: &[],
                    shortfalls: &short,
                    ticks: &ticks,
                    figure,
                    axis: figure,
                    place,
                    legend: TrendLegend::Latest,
                    readout: TrendReadout::Pointer,
                },
                0.32,
            ),
            (
                "Boxes a quarter-day, piled",
                TrendChartVm {
                    x: (-3.0, 71.0),
                    range: TrendRange::FromZero,
                    series: &columns,
                    bands: &[],
                    shortfalls: &[],
                    ticks: &ticks,
                    figure,
                    axis: figure,
                    place,
                    legend: TrendLegend::Names,
                    readout: TrendReadout::Pointer,
                },
                0.26,
            ),
        ];
        let title = 20.0;
        let gap = 18.0;
        let room = area.h - (title + gap) * charts.len() as f32;
        let mut y = area.y;
        for (name, vm, share) in charts {
            let r = Rect::new(area.x, y, area.w, title);
            p.text_in(
                name,
                r,
                p.size(TextSize::Md),
                p.theme.color.text_primary,
                Align::Start,
            );
            y += title;
            let h = room * share;
            trend_chart(p, &vm, Rect::new(area.x, y, area.w, h));
            y += h + gap;
        }
    }
}
