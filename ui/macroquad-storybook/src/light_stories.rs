//! Stories for `macroquad_app::AppLight`: the shader backdrop behind a
//! shell's body, and a shadow, a glow and a sheen on cards over it, at a
//! phone's width (the bottom bar) and a desk's (the rail).
//!
//! Not in the golden corpus: the backdrop is a gradient with a pixel of
//! dither in it, which no two GPUs round alike. The story says in words
//! whether the shaders compiled, so a capture's text report tells a lit
//! picture from the flat one a backend without GLSL draws.

use macroquad::prelude::*;
use macroquad_app::{
    AppBar, AppLight, Glyph, Insets, NavItem, NavPlace, POINTER_W, bottom_nav, nav_rail,
    shell_layout,
};
use macroquad_widgets::theme::with_alpha;
use macroquad_widgets::{
    Align, Line, NoteShadow, Painter, TextSize, fill_rounded, note, note_rect,
};

use crate::text_stories::Width;

/// What a card over the backdrop shows.
#[derive(Clone, Copy)]
enum Lit {
    /// Raised: a soft shadow under it.
    Shadow,
    /// Picked: the theme's cyan spilling from behind it.
    Glow,
    /// Under the pointer: a band of light across its art.
    Sheen,
}

impl Lit {
    const ALL: [Self; 3] = [Self::Shadow, Self::Glow, Self::Sheen];

    fn name(self) -> &'static str {
        match self {
            Self::Shadow => "Shadow",
            Self::Glow => "Glow",
            Self::Sheen => "Sheen",
        }
    }

    fn says(self) -> &'static str {
        match self {
            Self::Shadow => "raised over the page",
            Self::Glow => "picked",
            Self::Sheen => "foil, mid sweep",
        }
    }
}

pub struct LightStory {
    width: Width,
}

impl LightStory {
    pub fn new(width: Width) -> Self {
        Self { width }
    }

    pub fn canvas(&self) -> Vec2 {
        match self.width {
            Width::Phone => vec2(self.width.points(), 760.0),
            Width::Desk => vec2(self.width.points(), 680.0),
        }
    }

    /// `light` is the storybook's one [`AppLight`]: it holds three of
    /// macroquad's thirty-two pipelines, so the stories share it.
    pub fn draw(&self, p: &Painter, area: Rect, light: &AppLight) {
        let canvas = self.canvas();
        let area = Rect::new(area.x, area.y, canvas.x.min(area.w), canvas.y.min(area.h));
        let layout = shell_layout(vec2(area.w, area.h), Insets::default(), true);
        let shift = |r: Rect| Rect::new(r.x + area.x, r.y + area.y, r.w, r.h);
        let c = p.theme.color;
        let clock = p.time() as f32;

        // The ground first, then everything on it.
        let body = shift(layout.body);
        draw_rectangle(area.x, area.y, area.w, area.h, c.bg_primary);
        light.backdrop(body, clock, &p.theme);

        let gutter = layout.gutter.max(16.0);
        let card = vec2(150.0, 204.0);
        let cols = (((body.w - gutter) / (card.x + gutter)).floor() as usize).max(1);
        let mut shadow_card = Rect::default();
        for (i, lit) in Lit::ALL.into_iter().enumerate() {
            let (col, row) = (i % cols, i / cols);
            let r = Rect::new(
                body.x + gutter + col as f32 * (card.x + gutter),
                body.y + 150.0 + row as f32 * (card.y + gutter),
                card.x,
                card.y,
            );
            match lit {
                Lit::Shadow => {
                    light.shadow(r, 14.0, 12.0);
                    shadow_card = r;
                }
                Lit::Glow => light.glow(r, 14.0, 18.0, with_alpha(c.accent_cyan, 0.55)),
                Lit::Sheen => {}
            }
            fill_rounded(r, 14.0, c.bg_secondary);
            let art = Rect::new(r.x, r.y, r.w, r.w);
            let hue = 0.11 + i as f32 * 0.27;
            let ch = |o: f32| 0.42 + 0.3 * ((hue + o) * std::f32::consts::TAU).cos();
            fill_rounded(art, 14.0, Color::new(ch(0.0), ch(0.667), ch(0.333), 1.0));
            if let Lit::Sheen = lit {
                // Mid sweep, whatever the clock: a capture must show the band.
                light.sheen(art, 14.0, 0.5, 0.85);
            }
            let cap = Rect::new(r.x + 10.0, art.bottom(), r.w - 20.0, r.h - r.w);
            let lines = [
                Line::new(lit.name(), p.size(TextSize::Md), c.text_primary),
                Line::new(lit.says(), p.size(TextSize::Base), c.text_muted).body(),
            ];
            p.stack_in(&lines, cap, Align::Start, 8.0);
        }

        // What the picture cannot say for itself.
        let state = match light.lit() {
            true => "shaders compiled: the page is lit",
            false => "shaders unavailable: the page is flat",
        };
        let pointer = match body.w >= POINTER_W {
            true => "a desk's body: cards answer the pointer",
            false => "a phone's body: the pointer is a finger",
        };
        let size = p.size(TextSize::Base);
        let words = Rect::new(body.x + gutter, body.y + 14.0, body.w - gutter * 2.0, 20.0);
        for (i, text) in [state, pointer].into_iter().enumerate() {
            let r = Rect::new(words.x, words.y + i as f32 * 22.0, words.w, words.h);
            let text = p.fit_body(text, size, r.w);
            p.body_in(&text, r, size, c.text_secondary, Align::Start);
        }

        // A note over the raised card, cast with the same light.
        let tag = Rect::new(shadow_card.x + 10.0, shadow_card.y + 10.0, 52.0, 22.0);
        fill_rounded(tag, 11.0, with_alpha(BLACK, 0.55));
        p.mono_in(
            "412",
            tag,
            p.size(TextSize::Sm),
            c.text_primary,
            Align::Center,
        );
        let lines = [
            Line::new("Floor 412 ADA", p.size(TextSize::Md), c.text_primary),
            Line::new(
                "cast by AppLight::shadow",
                p.size(TextSize::Base),
                c.text_muted,
            )
            .body(),
        ];
        let r = note_rect(p, tag, body, &lines, 0.0);
        let cast = |r: Rect, radius: f32| light.shadow(r, radius, 10.0);
        note(p, r, &lines, NoteShadow::Cast(&cast));

        let _ = AppBar::new("Collections")
            .subtitle("the backdrop meets the bar with no seam")
            .show(p, shift(layout.bar), shift(layout.bar_row));
        let items = [
            NavItem::new(Glyph::Grid, "Browse"),
            NavItem::new(Glyph::Tag, "Sell"),
            NavItem::new(Glyph::Chart, "Market"),
        ];
        match layout.nav {
            Some(NavPlace::Bottom { band, row }) => {
                let _ = bottom_nav(p, shift(band), shift(row), &items, 0);
            }
            Some(NavPlace::Rail(rail)) => {
                let _ = nav_rail(p, shift(rail), &items, 0);
            }
            None => {}
        }
    }
}
