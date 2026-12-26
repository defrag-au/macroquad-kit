//! Stories for `macroquad_gamekit::Spring` beside `Animated`: the same
//! targets, changed mid-move, once with an ease and twice with a spring.
//!
//! Each lane has the thing moving over a chart of its speed. The ease's speed
//! breaks at every change of target, which is the hitch an eye catches; the
//! springs' speed bends. The whole loop is computed up front, so any `--at`
//! shows the same charts with the playhead somewhere else.
//!
//! Not in the golden corpus (`tests/visual.rs`): new, and a golden set is
//! several platforms to bless.

use macroquad::prelude::*;
use macroquad_gamekit::{Animated, Ease, Feel, Spring};
use macroquad_widgets::shape::{draw_circle, draw_circle_lines};
use macroquad_widgets::theme::with_alpha;
use macroquad_widgets::{Align, Painter, TextSize, fill_rounded};

use crate::text_stories::Width;

/// A change of target: when, and to where along the rail (0..=1).
struct Cue {
    at: f32,
    to: f32,
}

/// Sent on further before it arrives, then turned back before it arrives.
const CUES: [Cue; 4] = [
    Cue { at: 0.4, to: 0.5 },
    Cue { at: 0.55, to: 1.0 },
    Cue { at: 1.9, to: 0.0 },
    Cue { at: 2.05, to: 0.7 },
];
const LOOP_SECS: f32 = 3.4;
const RATE: f32 = 60.0;

#[derive(Clone, Copy)]
enum Lane {
    Eased,
    Smooth,
    Bouncy,
}

impl Lane {
    const ALL: [Self; 3] = [Self::Eased, Self::Smooth, Self::Bouncy];

    fn name(self) -> &'static str {
        match self {
            Self::Eased => "Animated",
            Self::Smooth => "Spring, smooth",
            Self::Bouncy => "Spring, bouncy",
        }
    }

    fn says(self) -> &'static str {
        match self {
            Self::Eased => "speed breaks at each new target",
            Self::Smooth => "speed carries over",
            Self::Bouncy => "carries over, and overshoots",
        }
    }

    /// Where it is on every frame of the loop. The ease takes as long as the
    /// springs do, so only the kind of motion differs.
    fn places(self) -> Vec<f32> {
        let mut eased = Animated::new(0.0);
        let mut spring = Spring::new(
            0.0,
            match self {
                Self::Eased | Self::Smooth => Feel::SMOOTH,
                Self::Bouncy => Feel::BOUNCY,
            },
        );
        let mut cues = CUES.iter().peekable();
        (0..=(LOOP_SECS * RATE) as usize)
            .map(|frame| {
                while let Some(cue) = cues.next_if(|c| c.at * RATE <= frame as f32 + 0.01) {
                    eased.to(cue.to, Feel::SMOOTH.duration, Ease::CubicOut);
                    spring.to(cue.to);
                }
                let place = match self {
                    Self::Eased => eased.get(),
                    Self::Smooth | Self::Bouncy => spring.get(),
                };
                eased.update(1.0 / RATE);
                spring.update(1.0 / RATE);
                place
            })
            .collect()
    }
}

struct Track {
    lane: Lane,
    places: Vec<f32>,
    /// Rails a second, frame to frame.
    speeds: Vec<f32>,
}

pub struct MotionStory {
    width: Width,
    tracks: [Track; 3],
    /// The fastest any lane goes, so the charts share a scale.
    top_speed: f32,
}

impl MotionStory {
    pub fn new(width: Width) -> Self {
        let tracks = Lane::ALL.map(|lane| {
            let places = lane.places();
            let speeds = places.windows(2).map(|w| (w[1] - w[0]) * RATE).collect();
            Track {
                lane,
                places,
                speeds,
            }
        });
        let top_speed = tracks
            .iter()
            .flat_map(|t| &t.speeds)
            .fold(0.0_f32, |top, s| top.max(s.abs()));
        Self {
            width,
            tracks,
            top_speed,
        }
    }

    pub fn canvas(&self) -> Vec2 {
        vec2(self.width.points(), 720.0)
    }

    pub fn draw(&self, p: &Painter, area: Rect) {
        let canvas = self.canvas();
        let area = Rect::new(area.x, area.y, canvas.x.min(area.w), canvas.y.min(area.h));
        draw_rectangle(area.x, area.y, area.w, area.h, p.theme.color.bg_primary);
        let now = p.time() as f32 % LOOP_SECS;
        let pad = 16.0;
        let h = (area.h - pad * 4.0) / 3.0;
        for (i, track) in self.tracks.iter().enumerate() {
            let y = area.y + pad + i as f32 * (h + pad);
            self.lane(
                p,
                track,
                Rect::new(area.x + pad, y, area.w - pad * 2.0, h),
                now,
            );
        }
    }

    fn lane(&self, p: &Painter, track: &Track, card: Rect, now: f32) {
        let c = p.theme.color;
        fill_rounded(card, 10.0, c.bg_secondary);
        let inner = Rect::new(card.x + 16.0, card.y, card.w - 32.0, card.h);
        let ink = match track.lane {
            Lane::Eased => c.warning,
            Lane::Smooth | Lane::Bouncy => c.accent_cyan,
        };

        let title = Rect::new(inner.x, card.y + 12.0, inner.w, 18.0);
        let size = p.size(TextSize::Md);
        p.text_in(track.lane.name(), title, size, c.text_primary, Align::Start);
        let says = Rect::new(inner.x, title.bottom() + 2.0, inner.w, 18.0);
        let size = p.size(TextSize::Base);
        p.body_in(
            track.lane.says(),
            says,
            size,
            c.text_secondary,
            Align::Start,
        );

        // The rail has room at its end for the bounce.
        let radius = 11.0;
        let rail_y = says.bottom() + 24.0;
        let rail_w = (inner.w - radius * 2.0) / 1.12;
        let along = |place: f32| inner.x + radius + place * rail_w;
        draw_line(along(0.0), rail_y, along(1.0), rail_y, 2.0, c.border);
        let target = CUES.iter().rev().find(|cue| cue.at <= now);
        let target = target.map_or(0.0, |cue| cue.to);
        draw_circle_lines(along(target), rail_y, radius + 3.0, 1.5, c.text_muted);
        let frame = (now * RATE) as usize;
        let place = track.places[frame.min(track.places.len() - 1)];
        draw_circle(along(place), rail_y, radius, ink);

        let top = rail_y + 26.0;
        let chart = Rect::new(inner.x, top, inner.w, card.bottom() - 14.0 - top);
        let x_at = |secs: f32| chart.x + secs / LOOP_SECS * chart.w;
        let mid = chart.y + chart.h * 0.5;
        let y_at = |speed: f32| mid - speed / self.top_speed * chart.h * 0.48;
        draw_line(chart.x, mid, chart.right(), mid, 1.0, c.border);
        for cue in &CUES {
            let x = x_at(cue.at);
            draw_line(x, chart.y, x, chart.bottom(), 1.0, c.border);
        }
        for (i, pair) in track.speeds.windows(2).enumerate() {
            // A speed belongs to the middle of the frame it was measured over.
            let (a, b) = ((i as f32 + 0.5) / RATE, (i as f32 + 1.5) / RATE);
            draw_line(x_at(a), y_at(pair[0]), x_at(b), y_at(pair[1]), 2.0, ink);
        }
        let x = x_at(now);
        draw_line(
            x,
            chart.y,
            x,
            chart.bottom(),
            1.5,
            with_alpha(c.text_primary, 0.6),
        );
        let label = Rect::new(chart.x, chart.y, chart.w, 14.0);
        p.body_in("speed", label, size, c.text_muted, Align::End);
    }
}
