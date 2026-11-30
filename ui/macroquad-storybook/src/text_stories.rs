//! Stories for the painter's body face and for `note`, the floating panel:
//! each at a phone's width and a desk's.
//!
//! The body face is `assets/NotoSans-Regular-latin.ttf`, a Latin subset of the
//! regular cut of the storybook's bold display face. Nothing in the kit draws
//! in it by default, so these are the only stories it changes.

use macroquad::prelude::*;
use macroquad_app::AppLight;
use macroquad_widgets::{
    Align, Button, ButtonVariant, Face, Line, NoteLine, NoteShadow, Painter, TextSize, edge,
    fill_rounded, note, note_lines, note_rect, surface,
};

/// How wide a story is drawn: one story per arm, as the shell's are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Width {
    Phone,
    Desk,
}

impl Width {
    pub fn points(self) -> f32 {
        match self {
            Self::Phone => 390.0,
            Self::Desk => 1100.0,
        }
    }
}

/// Which piece a story shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextView {
    /// The display and body faces side by side: captions at each small size,
    /// a row's title over its subtitle, wrapped prose, and text against each
    /// edge of a box.
    BodyFace,
    /// Notes over, under and beside their anchors, one with a button, one cut
    /// to fit narrow bounds.
    Note,
}

pub struct TextStory {
    view: TextView,
    width: Width,
    /// What the note's button last did, so a press is seen to land.
    copied: u32,
}

/// A caption long enough to show a weight, short enough for a phone.
const CAPTION: &str = "Listed 3 days ago · 412 ADA floor";

const PROSE: &str = "Holders are counted once a day, at the first block after \
                     midnight UTC. A wallet that sells before then is not counted \
                     for that day, and one that buys is counted from the next.";

impl TextStory {
    pub fn new(view: TextView, width: Width) -> Self {
        Self {
            view,
            width,
            copied: 0,
        }
    }

    pub fn canvas(&self) -> Vec2 {
        let h = match (self.view, self.width) {
            (TextView::BodyFace, Width::Phone) => 900.0,
            (TextView::BodyFace, Width::Desk) => 520.0,
            (TextView::Note, _) => 700.0,
        };
        vec2(self.width.points(), h)
    }

    /// `light` casts one note's soft shadow: the storybook's one
    /// [`AppLight`], shared because it holds three of macroquad's thirty-two
    /// pipelines.
    pub fn draw(&mut self, p: &Painter, area: Rect, light: &AppLight) {
        let canvas = self.canvas();
        let area = Rect::new(area.x, area.y, canvas.x.min(area.w), canvas.y.min(area.h));
        match self.view {
            TextView::BodyFace => self.body_face(p, area),
            TextView::Note => self.notes(p, area, light),
        }
    }

    fn body_face(&self, p: &Painter, area: Rect) {
        const GAP: f32 = 28.0;
        let (cols, col_w) = match self.width {
            Width::Phone => (1, area.w),
            Width::Desk => (2, (area.w - GAP) * 0.5),
        };
        let sections: [fn(&Painter, Rect) -> f32; 5] = [weights, rows, prose, edges, fallback];
        // Down the first column, then the second: three sections and two.
        let (mut col, mut y) = (0, area.y);
        for (i, section) in sections.iter().enumerate() {
            if cols == 2 && i == 2 {
                col = 1;
                y = area.y;
            }
            let x = area.x + col as f32 * (col_w + GAP);
            y += section(p, Rect::new(x, y, col_w, 0.0)) + GAP;
        }
    }

    fn notes(&mut self, p: &Painter, area: Rect, light: &AppLight) {
        let c = p.theme.color;
        let small = p.size(TextSize::Sm);
        let heading = |text: &str, y: f32| {
            let r = Rect::new(area.x, y, area.w, 18.0);
            p.text_in(text, r, small, c.text_muted, Align::Start);
        };
        let anchor = |r: Rect, label: &str| {
            fill_rounded(r, 12.0, c.bg_secondary);
            p.text_in(label, r, small, c.text_secondary, Align::Center);
        };
        let lines = [
            NoteLine::new("Floor 412 ADA", p.size(TextSize::Md), c.text_primary),
            NoteLine::new("3 listed under it", p.size(TextSize::Base), c.text_muted).body(),
            // The widest line, and whole: the note is sized from it.
            NoteLine::new("stake1u8a9ylwjx6w3", p.size(TextSize::Base), c.accent_cyan).mono(),
        ];
        let lines = note_lines(&lines);

        heading("bounds: over, under, and kept inside", area.y);
        let bounds = Rect::new(area.x, area.y + 22.0, area.w, 440.0);
        edge(bounds, 2.0, c.border);
        let tag = vec2(84.0, 24.0);
        // Low enough that the notes over these clear the one under the top.
        let mid = bounds.y + bounds.h * 0.6;

        // No room above: it goes under.
        let top = Rect::new(
            bounds.center().x - tag.x * 0.5,
            bounds.y + 6.0,
            tag.x,
            tag.y,
        );
        anchor(top, "at the top");
        let r = note_rect(p, top, bounds, &lines, 0.0);
        note(p, r, &lines, NoteShadow::Offset);

        // Against the left edge: centred on its anchor it would leave the
        // bounds, so it is moved in.
        let left = Rect::new(bounds.x + 2.0, mid, tag.x, tag.y);
        anchor(left, "left edge");
        let r = note_rect(p, left, bounds, &lines, 0.0);
        note(p, r, &lines, NoteShadow::Offset);

        // Against the right edge, with room for a button and the host's own
        // soft shadow.
        let right = Rect::new(bounds.right() - tag.x - 2.0, mid, tag.x, tag.y);
        anchor(right, "right edge");
        let r = note_rect(p, right, bounds, &lines, 40.0);
        let cast = |r: Rect, radius: f32| light.shadow(r, radius, 10.0);
        let room = note(p, r, &lines, NoteShadow::Cast(&cast));
        let button = Rect::new(room.x, room.bottom() - 30.0, room.w, 30.0);
        if Button::new("Copy address")
            .variant(ButtonVariant::Tonal)
            .text_size(TextSize::Md)
            .show(p, button)
        {
            self.copied += 1;
        }

        // Room on every side: over its anchor and centred on it.
        let centre = Rect::new(
            bounds.center().x - tag.x * 0.5,
            bounds.y + bounds.h * 0.88,
            tag.x,
            tag.y,
        );
        anchor(centre, "in the open");
        let r = note_rect(p, centre, bounds, &lines, 0.0);
        note(p, r, &lines, NoteShadow::Offset);

        // Bounds narrower than the widest line: the note is as wide as they
        // allow and the line is cut, not run out of the panel.
        let y = bounds.bottom() + 16.0;
        heading("narrow bounds: the long line is cut to fit", y);
        let narrow = Rect::new(area.x, y + 22.0, 220.0, 150.0);
        edge(narrow, 2.0, c.border);
        let long = [
            NoteLine::new(
                "Hodlcroft Toolheads Genesis Collection",
                p.size(TextSize::Md),
                c.text_primary,
            ),
            NoteLine::new(
                "counted at the first block after midnight UTC",
                p.size(TextSize::Base),
                c.text_muted,
            )
            .body(),
        ];
        let long = note_lines(&long);
        let foot = Rect::new(
            narrow.center().x - tag.x * 0.5,
            narrow.bottom() - tag.y - 8.0,
            tag.x,
            tag.y,
        );
        anchor(foot, "narrow");
        let r = note_rect(p, foot, narrow, &long, 0.0);
        note(p, r, &long, NoteShadow::Flat);

        let said = format!("copy pressed {} times", self.copied);
        let r = Rect::new(narrow.right() + 16.0, narrow.y, 150.0, 18.0);
        p.body_in(&said, r, small, c.text_muted, Align::Start);
    }
}

/// A section's heading; returns the height it took.
fn heading(p: &Painter, at: Rect, text: &str) -> f32 {
    let r = Rect::new(at.x, at.y, at.w, 18.0);
    let size = p.size(TextSize::Sm);
    p.text_in(text, r, size, p.theme.color.text_muted, Align::Start);
    24.0
}

/// The same caption in both faces at each small size: what the body face is
/// for.
fn weights(p: &Painter, at: Rect) -> f32 {
    let c = p.theme.color;
    let mut y = at.y + heading(p, at, "display over body, at each small size");
    for step in [TextSize::Sm, TextSize::Base, TextSize::Md, TextSize::Lg] {
        let size = p.size(step);
        let row = size + 8.0;
        for face in [Face::Display, Face::Body] {
            let r = Rect::new(at.x, y, at.w, row);
            let ink = match face {
                Face::Body => c.text_secondary,
                _ => c.text_primary,
            };
            let line = Line::new(CAPTION, size, ink).in_face(face);
            p.stack_in(&[line], r, Align::Start, 0.0);
            y += row;
        }
        y += 6.0;
    }
    y - at.y
}

/// A list row twice: every line in the display face, then its secondary
/// lines in the body face.
fn rows(p: &Painter, at: Rect) -> f32 {
    let c = p.theme.color;
    let mut y = at.y + heading(p, at, "a row: all display, then body under the title");
    for secondary in [Face::Display, Face::Body] {
        let card = Rect::new(at.x, y, at.w, 64.0);
        surface(p, card);
        let inner = Rect::new(card.x + 14.0, card.y, card.w - 28.0, card.h);
        let title = [
            Line::new("Toolhead #0412", p.size(TextSize::Lg), c.text_primary),
            Line::new(
                "Held 214 days · never listed",
                p.size(TextSize::Md),
                c.text_muted,
            )
            .in_face(secondary),
        ];
        p.stack_in(&title, inner, Align::Start, 9.0);
        let figure = [
            Line::new("412 ADA", p.size(TextSize::Lg), c.text_primary).mono(),
            Line::new("floor", p.size(TextSize::Md), c.text_muted).in_face(secondary),
        ];
        p.stack_in(&figure, inner, Align::End, 9.0);
        y += card.h + 10.0;
    }
    y - at.y - 10.0
}

/// A paragraph wrapped and drawn in the body face, in a box at the width it
/// was wrapped to: a line that runs past the box was measured in the wrong
/// face.
fn prose(p: &Painter, at: Rect) -> f32 {
    let c = p.theme.color;
    let head = heading(p, at, "prose: wrapped and drawn in the body face");
    let size = p.size(TextSize::Md);
    let w = at.w.min(420.0);
    let lines = p.wrap_body(PROSE, size, w - 20.0);
    let line_h = size * 1.5;
    let frame = Rect::new(at.x, at.y + head, w, lines.len() as f32 * line_h + 16.0);
    edge(frame, 2.0, c.border);
    for (i, l) in lines.iter().enumerate() {
        let r = Rect::new(
            frame.x + 10.0,
            frame.y + 8.0 + i as f32 * line_h,
            w - 20.0,
            line_h,
        );
        p.body_in(l, r, size, c.text_secondary, Align::Start);
    }
    head + frame.h
}

/// Body text against each edge of a box, and one cut to fit: each sits on
/// its edge only if it is measured in the face it is drawn in.
fn edges(p: &Painter, at: Rect) -> f32 {
    let c = p.theme.color;
    let head = heading(p, at, "body text at start, centre and end, and cut to fit");
    let size = p.size(TextSize::Md);
    let w = at.w.min(300.0);
    let mut y = at.y + head;
    let cut = p.fit_body(
        "counted at the first block after midnight UTC",
        size,
        w - 12.0,
    );
    for (text, align) in [
        ("at the start", Align::Start),
        ("in the centre", Align::Center),
        ("412 ADA at the end", Align::End),
        (cut.as_str(), Align::End),
    ] {
        let frame = Rect::new(at.x, y, w, 26.0);
        edge(frame, 2.0, c.border);
        let inner = Rect::new(frame.x + 6.0, frame.y, frame.w - 12.0, frame.h);
        p.body_in(text, inner, size, c.text_secondary, align);
        y += 32.0;
    }
    y - at.y - 6.0
}

/// A host that supplied no body face: the body calls draw in the display
/// face, measured as such.
fn fallback(p: &Painter, at: Rect) -> f32 {
    let c = p.theme.color;
    let head = heading(p, at, "no body face supplied: body() is the display face");
    let plain = p.with_tap(None).with_body(None);
    let size = p.size(TextSize::Md);
    let w = at.w.min(300.0);
    let frame = Rect::new(at.x, at.y + head, w, 26.0);
    edge(frame, 2.0, c.border);
    let inner = Rect::new(frame.x + 6.0, frame.y, frame.w - 12.0, frame.h);
    plain.body_in(
        "412 ADA at the end",
        inner,
        size,
        c.text_secondary,
        Align::End,
    );
    head + frame.h
}
