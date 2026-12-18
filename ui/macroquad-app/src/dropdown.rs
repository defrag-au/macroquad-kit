//! `Dropdown` — one choice from a list that is too long to lay out as chips:
//! a compact trigger showing the current choice, and a menu that opens over
//! the page under it, scrolls when it is long, and closes on a choice, a tap
//! anywhere else or Escape.
//!
//! Two calls a frame, because the menu must be drawn over everything the
//! screen draws after the trigger: [`Dropdown::trigger`] where the control
//! sits in the layout, and [`Dropdown::menu`] last. While the menu is open
//! every tap is the dropdown's: the host withholds it from what is under the
//! menu with [`Dropdown::takes`], and its scrolling — the wheel and a drag,
//! over the menu or not — with [`Dropdown::page_input`]: the open menu is the
//! focused control, and nothing under it moves until it is closed.
//!
//! ```ignore
//! // In the layout:
//! let w = Dropdown::trigger_width(&p, &label, Some(Glyph::Sort));
//! self.group.trigger(&p, Rect::new(x, y, w, CHIP_H), &label, Some(Glyph::Sort));
//! let tap = if self.group.takes(p.tap) { None } else { p.tap };
//! // ... everything else, hit-tested with `tap` ...
//! // Last:
//! if let Some(i) = self.group.menu(&p, &input, body, &names, selected, dt) {
//!     choose(i);
//! }
//! ```

use macroquad::prelude::*;
use macroquad_widgets::{
    Align, Painter, Scroll, ScrollInput, fill_rounded, stroke_rounded, theme::with_alpha,
};
use ui_theme::TextSize;

use crate::chips::CHIP_H;
use crate::glyph::{Glyph, draw_glyph};

/// One row of the menu: a finger's height.
const ROW_H: f32 = 44.0;
/// The tallest the menu grows before it scrolls.
const MENU_MAX_H: f32 = 360.0;
/// Inside the trigger, on either side.
const PAD: f32 = 14.0;
/// Room for the chevron at the trigger's end.
const CHEVRON_W: f32 = 18.0;
/// Between the trigger and its menu.
const DROP_GAP: f32 = 6.0;
/// The menu's corner.
const MENU_R: f32 = 12.0;

/// See the [module docs](self).
#[derive(Clone, Debug, Default)]
pub struct Dropdown {
    open: bool,
    /// Where the trigger was last drawn: what the menu hangs from.
    anchor: Rect,
    /// Where the menu was last drawn, while open.
    placed: Option<Rect>,
    scroll: Scroll,
}

impl Dropdown {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Open it, as a capture does to show the menu.
    pub fn open(&mut self) {
        self.open = true;
        self.scroll.set(0.0);
    }

    pub fn close(&mut self) {
        self.open = false;
        self.placed = None;
    }

    /// Whether `tap` is the dropdown's this frame: while the menu is open,
    /// every tap is (a choice, or a tap outside that closes it), so nothing
    /// under the menu should act on it. Ask before hit-testing the page.
    pub fn takes(&self, tap: Option<Vec2>) -> bool {
        self.open && tap.is_some()
    }

    /// The scrolling the page under the dropdown gets this frame: all of
    /// `input` while the menu is shut, none while it is open — wherever the
    /// pointer is. Only covering the menu's own rect let the wheel beside it
    /// (or in the frame it opened, before it was placed) scroll the page.
    pub fn page_input(&self, input: &ScrollInput) -> ScrollInput {
        match self.open {
            true => ScrollInput::none(),
            false => *input,
        }
    }

    /// Whether the open menu is over `at`: what is under it there should not
    /// light up under the pointer.
    pub fn covers(&self, at: Vec2) -> bool {
        self.placed.is_some_and(|r| r.contains(at))
    }

    /// How wide a trigger needs to be for `label`, with its glyph.
    pub fn trigger_width(p: &Painter, label: &str, glyph: Option<Glyph>) -> f32 {
        let lead = glyph.map_or(0.0, |_| 20.0);
        PAD + lead + p.measure(label, p.size(TextSize::Base)).width + 8.0 + CHEVRON_W + PAD * 0.6
    }

    /// The trigger, at `r`: `label` (the current choice, or what choosing
    /// does when there is none) and a chevron, lit while the menu is open.
    /// A tap opens or closes the menu. [`CHIP_H`] tall sits it in a chip row.
    pub fn trigger(&mut self, p: &Painter, r: Rect, label: &str, glyph: Option<Glyph>) {
        let c = &p.theme.color;
        self.anchor = r;
        let hit = p.interact(r, true);
        if hit.clicked {
            match self.open {
                true => self.close(),
                false => self.open(),
            }
        }
        let radius = r.h.min(CHIP_H) * 0.5;
        let (fill, edge) = match (self.open, hit.pressed || hit.hover) {
            (true, _) => (with_alpha(c.accent, 0.20), with_alpha(c.accent, 0.7)),
            (false, true) => (c.bg_highlight, c.border),
            (false, false) => (c.bg_secondary, c.border),
        };
        fill_rounded(r, radius, fill);
        stroke_rounded(r, radius, 1.0, edge);
        let mut x = r.x + PAD;
        if let Some(g) = glyph {
            let gr = Rect::new(x - 4.0, r.center().y - 8.0, 16.0, 16.0);
            draw_glyph(g, gr, c.text_secondary);
            x += 20.0;
        }
        let size = p.size(TextSize::Base);
        let text_w = (r.right() - PAD * 0.6 - CHEVRON_W - x).max(0.0);
        let text = p.fit(label, size, text_w);
        p.text_in(
            &text,
            Rect::new(x, r.y, text_w, r.h),
            size,
            c.text_primary,
            Align::Start,
        );
        let tip = vec2(r.right() - PAD * 0.6 - CHEVRON_W * 0.5, r.center().y);
        chevron(tip, self.open, c.text_secondary);
    }

    /// The open menu, under the trigger (over it, when there is more room
    /// above), kept inside `bounds`: one row per option, `selected` checked.
    /// Draw it after everything else. Returns the option tapped, which also
    /// closes it; a tap anywhere else, or Escape, closes it with no choice.
    pub fn menu(
        &mut self,
        p: &Painter,
        input: &ScrollInput,
        bounds: Rect,
        options: &[&str],
        selected: Option<usize>,
        dt: f32,
    ) -> Option<usize> {
        if !self.open {
            return None;
        }
        if is_key_pressed(KeyCode::Escape) {
            self.close();
            return None;
        }
        let c = &p.theme.color;
        let size = p.size(TextSize::Base);
        let widest = options
            .iter()
            .map(|o| p.measure(o, size).width)
            .fold(0.0, f32::max);
        let w = (widest + PAD * 2.0 + 24.0)
            .max(self.anchor.w)
            .min(bounds.w - 16.0);
        let content_h = options.len() as f32 * ROW_H + 8.0;
        let below = bounds.bottom() - self.anchor.bottom() - DROP_GAP - 8.0;
        let above = self.anchor.y - bounds.y - DROP_GAP - 8.0;
        let room = match below >= content_h.min(MENU_MAX_H) || below >= above {
            true => below,
            false => above,
        };
        let h = content_h.min(MENU_MAX_H).min(room.max(ROW_H + 8.0));
        let y = match room == below {
            true => self.anchor.bottom() + DROP_GAP,
            false => self.anchor.y - DROP_GAP - h,
        };
        let x = self
            .anchor
            .x
            .min(bounds.right() - 8.0 - w)
            .max(bounds.x + 8.0);
        let r = Rect::new(x, y, w, h);
        self.placed = Some(r);

        // A soft shadow under it, then the panel.
        for (grow, alpha) in [(10.0, 0.06), (6.0, 0.08), (3.0, 0.12)] {
            let s = Rect::new(
                r.x - grow,
                r.y - grow + 4.0,
                r.w + grow * 2.0,
                r.h + grow * 2.0,
            );
            fill_rounded(s, MENU_R + grow, with_alpha(BLACK, alpha));
        }
        fill_rounded(r, MENU_R, c.bg_secondary);
        stroke_rounded(r, MENU_R, 1.0, c.border);

        let inner = Rect::new(r.x, r.y + 4.0, r.w, r.h - 8.0);
        let max = (content_h - 8.0 - inner.h).max(0.0);
        self.scroll.update(inner, input, Some(max), dt);
        let tap = self.scroll.filter_tap(p.tap);
        let offset = self.scroll.offset();
        let mut chosen = None;
        macroquad_gamekit::clip::with_clip(inner, || {
            let first = (offset / ROW_H).floor().max(0.0) as usize;
            let last = (((offset + inner.h) / ROW_H).ceil() as usize).min(options.len());
            for (i, option) in options.iter().enumerate().take(last).skip(first) {
                let row = Rect::new(
                    inner.x + 4.0,
                    inner.y + i as f32 * ROW_H - offset,
                    inner.w - 8.0,
                    ROW_H,
                );
                let hit = p.interact(row, true);
                let on = selected == Some(i);
                if on {
                    fill_rounded(row, 8.0, with_alpha(c.accent, 0.16));
                } else if hit.hover || hit.pressed {
                    fill_rounded(row, 8.0, c.bg_highlight);
                }
                if on {
                    let g = Rect::new(row.x + 8.0, row.center().y - 8.0, 16.0, 16.0);
                    draw_glyph(Glyph::Check, g, c.accent);
                }
                let text = Rect::new(row.x + 32.0, row.y, row.w - 40.0, row.h);
                let label = p.fit(option, size, text.w);
                let ink = match on {
                    true => c.text_primary,
                    false => c.text_secondary,
                };
                p.text_in(&label, text, size, ink, Align::Start);
                if tap.is_some_and(|t| row.contains(t) && inner.contains(t)) {
                    chosen = Some(i);
                }
            }
        });
        // A thin bar says there is more than shows.
        if max > 0.0 {
            let bar_h = (inner.h * inner.h / (content_h - 8.0)).max(24.0);
            let at = inner.y + (inner.h - bar_h) * (offset / max).clamp(0.0, 1.0);
            fill_rounded(
                Rect::new(r.right() - 5.0, at, 3.0, bar_h),
                1.5,
                with_alpha(c.text_muted, 0.5),
            );
        }

        // A tap on the trigger is the trigger's own (it toggles the menu); any
        // other outside the menu closes it.
        let outside = p
            .tap
            .is_some_and(|t| !r.contains(t) && !self.anchor.contains(t));
        if chosen.is_some() || outside {
            self.close();
        }
        chosen
    }
}

/// The trigger's chevron, centred on `at`: pointing down while closed, up
/// while open.
fn chevron(at: Vec2, open: bool, color: Color) {
    let (w, h) = (5.0, 3.0);
    let dy = match open {
        true => -h,
        false => h,
    };
    let tip = vec2(at.x, at.y + dy * 0.5);
    let left = vec2(at.x - w, at.y - dy * 0.5);
    let right = vec2(at.x + w, at.y - dy * 0.5);
    draw_line(left.x, left.y, tip.x, tip.y, 1.6, color);
    draw_line(tip.x, tip.y, right.x, right.y, 1.6, color);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_open_menu_takes_every_tap_and_a_closed_one_none() {
        let mut d = Dropdown::new();
        let tap = Some(vec2(10.0, 10.0));
        assert!(!d.takes(tap));
        d.open();
        assert!(d.takes(tap));
        assert!(!d.takes(None));
        d.close();
        assert!(!d.takes(tap));
        assert!(!d.covers(vec2(10.0, 10.0)));
    }

    #[test]
    fn an_open_menu_keeps_all_the_scrolling_from_the_page() {
        let input = ScrollInput {
            wheel: vec2(0.0, 40.0),
            drag: Some(vec2(5.0, 5.0)),
            ..ScrollInput::none()
        };
        let mut d = Dropdown::new();
        assert_eq!(d.page_input(&input), input);
        // Open but not yet placed (the frame it opens), and the pointer nowhere near it.
        d.open();
        assert_eq!(d.page_input(&input), ScrollInput::none());
        d.close();
        assert_eq!(d.page_input(&input), input);
    }
}
