//! `CommandPalette` — a keyboard-first launcher over a stack of contexts the
//! app resolves each frame: ⌘K (Ctrl-K) opens it over the screen, typing
//! narrows it, and a choice either runs or opens the next list.
//!
//! At the root the app lists what can be done now. A [`RowKind::Branch`] row
//! descends into a context of its own (pick a collection, pick a trait) and a
//! [`RowKind::Leaf`] row is handed back as [`PaletteAction::Invoke`] and the
//! palette closes. Escape climbs one level, and closes only at the root; a tap
//! outside closes it from anywhere.
//!
//! ## A stack, not a tree
//!
//! The palette holds only the path the reader is on. The app answers one
//! question a frame — given [`CommandPalette::path`] and
//! [`CommandPalette::query`], which rows? — so a context with thousands of
//! entries, or one still loading, is never registered up front. Match the
//! whole path, never its last element: a level means nothing without the
//! ones above it.
//!
//! ```ignore
//! palette.shortcut(&mut keyboard);                 // ⌘K / Ctrl-K toggles it
//! let tap = if palette.takes(p.tap) { None } else { p.tap };
//! // ... the screen, with `tap` ...
//! let rows = match palette.path().as_slice() {
//!     [] => rank_rows(&root, palette.query(), 9),
//!     ["goto"] => rank_rows(&collections, palette.query(), 12),
//!     _ => Vec::new(),
//! };
//! if let PaletteAction::Invoke { id, path } =
//!     palette.show(&p, &mut keyboard, &input, stage, &rows, "Search…", dt)
//! {
//!     run(&id, &path);
//! }
//! ```
//!
//! The palette does not rank: rows are shown in the order given. [`rank_rows`]
//! is the default for a small in-memory set, the same tiers egui's palette
//! ranks by. Keys pressed in the palette's field reach it on the web too (the
//! page counts them: see [`crate::ListKeys`]).

use macroquad::prelude::*;
use macroquad_widgets::{
    Align, Line, Painter, Scroll, ScrollInput, fill_rounded, stroke_rounded, theme::with_alpha,
};
use ui_theme::TextSize;

use crate::glyph::{Glyph, draw_glyph};
use crate::input::{FIELD_H, FieldKind, Keyboard, TextField};

/// The panel's widest, in points: a launcher reached by muscle memory should
/// land in the same place at every size.
const PANEL_W: f32 = 560.0;
const ROW_H: f32 = 52.0;
/// Rows shown before the list scrolls.
const VISIBLE_ROWS: usize = 8;
const PAD: f32 = 12.0;
const BACK_H: f32 = 30.0;

/// Whether choosing a row runs it or opens a list of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowKind {
    /// Handed back as [`PaletteAction::Invoke`]; the palette closes.
    Leaf,
    /// Descends: the row's id becomes the next part of the path.
    Branch,
}

/// One row of the palette.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaletteRow {
    /// What [`PaletteAction::Invoke`] carries (a leaf), or the path part a
    /// branch opens.
    pub id: String,
    pub title: String,
    /// A second line: what choosing it will do, or where it leads.
    pub subtitle: Option<String>,
    pub kind: RowKind,
}

impl PaletteRow {
    pub fn leaf(id: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            subtitle: None,
            kind: RowKind::Leaf,
        }
    }

    pub fn branch(id: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            kind: RowKind::Branch,
            ..Self::leaf(id, title)
        }
    }

    pub fn subtitle(mut self, subtitle: impl Into<String>) -> Self {
        self.subtitle = Some(subtitle.into());
        self
    }
}

/// `rows` narrowed to `query` and ranked, at most `limit`; with no query, the
/// first `limit` as given. Tiers, best first: the title exactly, a prefix of
/// the title, a prefix of one of its words, anywhere in the title, anywhere
/// in the subtitle. Within a tier the given order stands.
pub fn rank_rows(rows: &[PaletteRow], query: &str, limit: usize) -> Vec<PaletteRow> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return rows.iter().take(limit).cloned().collect();
    }
    let mut scored: Vec<(u8, usize)> = rows
        .iter()
        .enumerate()
        .filter_map(|(i, row)| {
            let title = row.title.to_lowercase();
            let tier = if title == q {
                0
            } else if title.starts_with(&q) {
                1
            } else if title.split_whitespace().any(|w| w.starts_with(&q)) {
                2
            } else if title.contains(&q) {
                3
            } else if row
                .subtitle
                .as_deref()
                .is_some_and(|s| s.to_lowercase().contains(&q))
            {
                4
            } else {
                return None;
            };
            Some((tier, i))
        })
        .collect();
    scored.sort_by_key(|&(tier, i)| (tier, i));
    scored
        .into_iter()
        .take(limit)
        .map(|(_, i)| rows[i].clone())
        .collect()
}

/// What the palette did this frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PaletteAction {
    None,
    /// A leaf was chosen: `id`, on `path` (the branches above it). The
    /// palette has closed.
    Invoke {
        id: String,
        path: Vec<String>,
    },
}

/// One level of the path: the branch chosen to open it (none at the root),
/// its title for the way back, and what was typed and highlighted in it.
#[derive(Clone, Debug, Default)]
struct Level {
    id: String,
    title: String,
    query: String,
    highlight: usize,
}

/// See the [module docs](self).
#[derive(Debug)]
pub struct CommandPalette {
    open: bool,
    /// Root first. Never empty while open.
    stack: Vec<Level>,
    field: TextField,
    scroll: Scroll,
    /// Where the mouse was last frame: a highlight follows the mouse only
    /// when it moves, so the keys are not fought by a pointer at rest.
    last_mouse: Vec2,
    /// Focus the field at the start of the next [`CommandPalette::show`],
    /// before it is drawn: on the web the page writes a field's text from
    /// what it was drawn with that frame unless it is focused, so focusing
    /// in the frame its text changed (a branch chosen with Enter, which also
    /// blurs it) would put the old text back.
    focus_next: bool,
}

impl CommandPalette {
    /// A closed palette, its search field known to the page as `field_id`.
    pub fn new(field_id: u32) -> Self {
        Self {
            open: false,
            stack: vec![Level::default()],
            field: TextField::new(field_id),
            scroll: Scroll::new(),
            last_mouse: Vec2::ZERO,
            focus_next: false,
        }
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Open at the root, empty, the field focused for typing.
    pub fn open(&mut self, keyboard: &mut Keyboard) {
        self.open = true;
        self.stack = vec![Level::default()];
        self.field.set(keyboard, "");
        self.scroll.set(0.0);
        self.focus_next = true;
    }

    pub fn close(&mut self, keyboard: &mut Keyboard) {
        if self.open && keyboard.editing() {
            keyboard.dismiss();
        }
        self.open = false;
        self.focus_next = false;
    }

    /// ⌘K or Ctrl-K, this frame: open it, or close it when open. Call once a
    /// frame, after [`Keyboard::begin`].
    pub fn shortcut(&mut self, keyboard: &mut Keyboard) {
        if keyboard.list_keys().palette {
            match self.open {
                true => self.close(keyboard),
                false => self.open(keyboard),
            }
        }
    }

    /// Whether `tap` is the palette's: while it is open every tap is (a
    /// choice, or one outside that closes it), so the screen under it must
    /// not act on it.
    pub fn takes(&self, tap: Option<Vec2>) -> bool {
        self.open && tap.is_some()
    }

    /// The branches chosen to reach the level shown, root first.
    pub fn path(&self) -> Vec<&str> {
        self.stack[1..].iter().map(|l| l.id.as_str()).collect()
    }

    /// What is typed at the level shown.
    pub fn query(&self) -> &str {
        &self.stack[self.stack.len() - 1].query
    }

    fn field_id(&self) -> u32 {
        self.field.id()
    }

    fn top(&mut self) -> &mut Level {
        let last = self.stack.len() - 1;
        &mut self.stack[last]
    }

    /// Climb one level, putting back what was typed there; at the root, close.
    fn back(&mut self, keyboard: &mut Keyboard) {
        if self.stack.len() <= 1 {
            self.close(keyboard);
            return;
        }
        self.stack.pop();
        let query = self.query().to_string();
        self.field.set(keyboard, &query);
        self.scroll.set(0.0);
        self.focus_next = true;
    }

    /// Draw the palette over `area` (the whole stage), when open, with this
    /// frame's `rows` for its path and query. `placeholder` is the field's,
    /// for the level shown. Draw it after everything else.
    #[allow(clippy::too_many_arguments)]
    pub fn show(
        &mut self,
        p: &Painter,
        keyboard: &mut Keyboard,
        input: &ScrollInput,
        area: Rect,
        rows: &[PaletteRow],
        placeholder: &str,
        dt: f32,
    ) -> PaletteAction {
        if !self.open {
            return PaletteAction::None;
        }
        let c = &p.theme.color;
        let keys = keyboard.list_keys();
        // A focus asked for since the last frame, before the field is drawn
        // with the text it now holds: see `focus_next`.
        if std::mem::take(&mut self.focus_next) {
            keyboard.focus(self.field_id());
        }

        // The screen behind, dimmed: it takes nothing while this is up.
        draw_rectangle(area.x, area.y, area.w, area.h, with_alpha(BLACK, 0.55));

        let w = PANEL_W.min(area.w - 24.0);
        let x = area.x + (area.w - w) * 0.5;
        let top = area.y + (area.h * 0.12).clamp(12.0, 96.0);
        let deep = self.stack.len() > 1;
        let back_h = if deep { BACK_H + 6.0 } else { 0.0 };
        let shown = rows.len().clamp(1, VISIBLE_ROWS);
        let list_h = shown as f32 * ROW_H;
        let h = PAD + back_h + FIELD_H + 8.0 + list_h + PAD;
        let panel = Rect::new(x, top, w, h.min(area.bottom() - top - 12.0));

        for (grow, alpha) in [(14.0, 0.05), (8.0, 0.08), (4.0, 0.12)] {
            let s = Rect::new(
                panel.x - grow,
                panel.y - grow + 6.0,
                panel.w + grow * 2.0,
                panel.h + grow * 2.0,
            );
            fill_rounded(s, 16.0 + grow, with_alpha(BLACK, alpha));
        }
        fill_rounded(panel, 16.0, c.bg_secondary);
        stroke_rounded(panel, 16.0, 1.0, c.border);

        let inner_x = panel.x + PAD;
        let inner_w = panel.w - PAD * 2.0;
        let mut y = panel.y + PAD;
        let mut back_tapped = false;

        // The way back, naming where the reader is.
        if deep {
            let crumb = self.stack[1..]
                .iter()
                .map(|l| l.title.as_str())
                .collect::<Vec<_>>()
                .join("  ›  ");
            let r = Rect::new(inner_x, y, inner_w, BACK_H);
            let hit = p.interact(r, true);
            if hit.hover || hit.pressed {
                fill_rounded(r, 8.0, c.bg_highlight);
            }
            draw_glyph(
                Glyph::Back,
                Rect::new(r.x + 4.0, r.center().y - 8.0, 16.0, 16.0),
                c.text_secondary,
            );
            let size = p.size(TextSize::Sm);
            let text = p.fit(&crumb, size, r.w - 32.0);
            p.text_in(
                &text,
                Rect::new(r.x + 26.0, r.y, r.w - 32.0, r.h),
                size,
                c.text_secondary,
                Align::Start,
            );
            back_tapped = hit.clicked;
            y += back_h;
        }

        let field_r = Rect::new(inner_x, y, inner_w, FIELD_H);
        let reply = self
            .field
            .show(p, keyboard, field_r, FieldKind::Search, placeholder);
        if reply.changed {
            let value = self.field.value().to_string();
            let top_level = self.top();
            top_level.query = value;
            top_level.highlight = 0;
            self.scroll.set(0.0);
        }
        y += FIELD_H + 8.0;

        // The rows, the highlighted one lit; the list scrolls past its cap.
        let list = Rect::new(inner_x, y, inner_w, (panel.bottom() - PAD - y).max(0.0));
        let max = (rows.len() as f32 * ROW_H - list.h).max(0.0);
        self.scroll.update(list, input, Some(max), dt);
        let n = rows.len();
        let mut highlight = self.top().highlight.min(n.saturating_sub(1));
        if n > 0 {
            if keys.down {
                highlight = (highlight + 1) % n;
            }
            if keys.up {
                highlight = (highlight + n - 1) % n;
            }
        }
        // Keep the highlight in view as the keys move it.
        if keys.up || keys.down {
            let row_top = highlight as f32 * ROW_H;
            let off = self.scroll.offset();
            if row_top < off {
                self.scroll.set(row_top);
            } else if row_top + ROW_H > off + list.h {
                self.scroll.set(row_top + ROW_H - list.h);
            }
        }
        let mouse = Vec2::from(mouse_position());
        let mouse_moved = mouse != self.last_mouse;
        self.last_mouse = mouse;
        let tap = self.scroll.filter_tap(p.tap);
        let offset = self.scroll.offset();
        let mut tapped_row = None;
        macroquad_gamekit::clip::with_clip(list, || {
            if rows.is_empty() {
                let size = p.size(TextSize::Sm);
                p.text_in("No matches", list, size, c.text_muted, Align::Center);
            }
            for (i, row) in rows.iter().enumerate() {
                let r = Rect::new(list.x, list.y + i as f32 * ROW_H - offset, list.w, ROW_H);
                if r.bottom() < list.y || r.y > list.bottom() {
                    continue;
                }
                let hit = p.interact(r, true);
                if hit.hover && mouse_moved {
                    highlight = i;
                }
                if i == highlight {
                    fill_rounded(r, 10.0, with_alpha(c.accent, 0.16));
                }
                let chevron = row.kind == RowKind::Branch;
                let text = Rect::new(
                    r.x + 12.0,
                    r.y,
                    r.w - 24.0 - if chevron { 20.0 } else { 0.0 },
                    r.h,
                );
                let title_size = p.size(TextSize::Md);
                let title = p.fit(&row.title, title_size, text.w);
                let ink = match i == highlight {
                    true => c.text_primary,
                    false => c.text_secondary,
                };
                match &row.subtitle {
                    Some(sub) => {
                        let sub_size = p.size(TextSize::Xs);
                        let sub = p.fit_body(sub, sub_size, text.w);
                        p.stack_in(
                            &[
                                Line::new(&title, title_size, ink),
                                Line::new(&sub, sub_size, c.text_muted).body(),
                            ],
                            text,
                            Align::Start,
                            6.0,
                        );
                    }
                    None => p.text_in(&title, text, title_size, ink, Align::Start),
                }
                if chevron {
                    let g = Rect::new(r.right() - 28.0, r.center().y - 8.0, 16.0, 16.0);
                    draw_chevron(g, c.text_muted);
                }
                if tap.is_some_and(|t| r.contains(t) && list.contains(t)) {
                    tapped_row = Some(i);
                }
            }
        });
        self.top().highlight = highlight;

        // What the frame decided: a back, a choice, an escape, a tap outside.
        let outside = p.tap.is_some_and(|t| !panel.contains(t));
        if outside {
            self.close(keyboard);
            return PaletteAction::None;
        }
        if back_tapped {
            self.back(keyboard);
            return PaletteAction::None;
        }
        let chosen = tapped_row.or((reply.submitted && n > 0).then_some(highlight));
        if let Some(i) = chosen {
            return self.choose(keyboard, &rows[i]);
        }
        if keys.escape {
            self.back(keyboard);
        }
        PaletteAction::None
    }

    /// A row chosen: a branch opens its level, a leaf is handed back.
    fn choose(&mut self, keyboard: &mut Keyboard, row: &PaletteRow) -> PaletteAction {
        match row.kind {
            RowKind::Branch => {
                self.stack.push(Level {
                    id: row.id.clone(),
                    title: row.title.clone(),
                    ..Level::default()
                });
                self.field.set(keyboard, "");
                self.scroll.set(0.0);
                self.focus_next = true;
                PaletteAction::None
            }
            RowKind::Leaf => {
                let path = self.path().iter().map(|s| s.to_string()).collect();
                self.close(keyboard);
                PaletteAction::Invoke {
                    id: row.id.clone(),
                    path,
                }
            }
        }
    }
}

/// A right-pointing chevron in `r`: this row opens a list.
fn draw_chevron(r: Rect, color: Color) {
    let c = r.center();
    let (w, h) = (3.0, 5.0);
    draw_line(c.x - w * 0.5, c.y - h, c.x + w, c.y, 1.6, color);
    draw_line(c.x + w, c.y, c.x - w * 0.5, c.y + h, 1.6, color);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows() -> Vec<PaletteRow> {
        vec![
            PaletteRow::leaf("a", "Go to Perps"),
            PaletteRow::leaf("b", "Perps Mini"),
            PaletteRow::leaf("c", "Clear the trait filter").subtitle("Browse and Sell"),
            PaletteRow::leaf("d", "Super Perps"),
            PaletteRow::leaf("e", "perps"),
        ]
    }

    #[test]
    fn exact_then_prefix_then_word_then_anywhere_then_subtitle() {
        let ids = |q: &str| -> Vec<String> {
            rank_rows(&rows(), q, 9).into_iter().map(|r| r.id).collect()
        };
        // "perps" exactly, then the title it starts, then the word starts.
        assert_eq!(ids("perps"), ["e", "b", "a", "d"]);
        assert_eq!(ids("browse"), ["c"], "the subtitle, last");
        assert!(ids("nothing").is_empty());
    }

    #[test]
    fn no_query_keeps_the_given_order_to_the_limit() {
        let ranked = rank_rows(&rows(), "  ", 2);
        assert_eq!(ranked.len(), 2);
        assert_eq!(ranked[0].id, "a");
    }

    #[test]
    fn the_path_is_the_branches_chosen() {
        let mut keyboard = Keyboard::new();
        let mut palette = CommandPalette::new(7);
        palette.open(&mut keyboard);
        assert!(palette.path().is_empty());
        let action = palette.choose(&mut keyboard, &PaletteRow::branch("goto", "Go to"));
        assert_eq!(action, PaletteAction::None);
        assert_eq!(palette.path(), ["goto"]);
        let action = palette.choose(&mut keyboard, &PaletteRow::leaf("perps", "Perps"));
        assert_eq!(
            action,
            PaletteAction::Invoke {
                id: "perps".to_string(),
                path: vec!["goto".to_string()],
            }
        );
        assert!(!palette.is_open(), "a leaf closes it");
    }

    #[test]
    fn a_branch_opens_empty_and_refocuses_once_its_field_is_redrawn() {
        // Typed "filter", chose "Filter by trait" with Enter: the next level
        // starts empty, and the focus waits for the field to be drawn empty,
        // or the page would put "filter" back.
        let mut keyboard = Keyboard::new();
        let mut palette = CommandPalette::new(7);
        palette.open(&mut keyboard);
        palette.field.set(&keyboard, "filter");
        palette.top().query = "filter".to_string();
        palette.focus_next = false;
        palette.choose(
            &mut keyboard,
            &PaletteRow::branch("filter", "Filter by trait"),
        );
        assert_eq!(palette.query(), "");
        assert_eq!(palette.field.value(), "");
        assert!(palette.focus_next, "focused next frame, not this one");
        // Back out: the root's text returns, and is focused the same way.
        palette.back(&mut keyboard);
        assert_eq!(palette.field.value(), "filter");
        assert!(palette.focus_next);
    }

    #[test]
    fn escape_climbs_a_level_and_closes_only_at_the_root() {
        let mut keyboard = Keyboard::new();
        let mut palette = CommandPalette::new(7);
        palette.open(&mut keyboard);
        palette.choose(&mut keyboard, &PaletteRow::branch("goto", "Go to"));
        palette.back(&mut keyboard);
        assert!(palette.is_open());
        assert!(palette.path().is_empty());
        palette.back(&mut keyboard);
        assert!(!palette.is_open());
    }
}
