//! Stories for `macroquad-app`, the app shell: the app bar, the navigation,
//! the text field, chips, toasts, the virtualised grid and list, each at a
//! phone's width (and the rail at a desk's), so a change to one is reviewed by
//! looking at it.
//!
//! The grid's cards are generated swatches, numbered: the grid is geometry and
//! a scroll, and these stories are about that, not about any collection.
//! `ui/macroquad-app/examples/shell.rs` is the whole shell in one app.

use macroquad::prelude::*;
use macroquad_app::{
    AppBar, ArtGrid, BarAction, CHIP_H, Chip, CommandPalette, CopyButton, CopyOutcome, Dropdown,
    FIELD_H, FieldKind, Glyph, GridSpec, Insets, Keyboard, Leading, List, ListSpec, NavItem,
    NavPlace, Page, PaletteAction, PaletteRow, TextArea, TextAreaSpec, TextField, Toasts, Tone,
    bottom_nav, chip_layout, chip_row, nav_rail, rank_rows, shell_layout,
};
use macroquad_gamekit::clip::with_clip;
use macroquad_widgets::{
    Align, ButtonVariant, Gesture, Painter, ScrollInput, TextSize, fill_rounded, stroke_rounded,
};

/// A phone's width: where every one of these is designed first.
const PHONE_W: f32 = 390.0;

/// The palette story's collections: what "Go to collection" lists, and the
/// screen behind it.
const COLLECTIONS: [&str; 12] = [
    "Perps",
    "Clay Nation",
    "BabyAlienClub",
    "Aquafarmers",
    "Space Ape Club",
    "Chilled Kongs",
    "Happy Hoppers Club",
    "Zombits",
    "GOAT Tribe",
    "KWIC - Keyboard Warriors Internet Cafe",
    "Pavia",
    "SpaceBudz",
];

fn collection_rows() -> Vec<PaletteRow> {
    COLLECTIONS
        .iter()
        .map(|name| PaletteRow::leaf(format!("collection:{name}"), *name).subtitle("6,000 assets"))
        .collect()
}

/// What the copy story's presses copy.
const ADDRESS: &str = "stake1u8a9ylwjx6w3qkn0fzzdtc7h4f0x3fq8kzxy2p3e4r5t6y7u8i9o0p";

/// Which part of the shell a story shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppView {
    /// The bar at the top level, inside a screen, and raised over content.
    Bar,
    /// The bottom bar at a phone's width, and the rail at a desk's.
    Nav,
    /// The text field empty and filled; click one to type into it.
    Field,
    /// Copy presses: one live, and the faces after a copy and a refusal. On
    /// the web the page lays a real button over each, which takes the tap.
    Copy,
    /// Filter chips wrapping across a phone, some on, some with counts.
    Chips,
    /// Dropdowns beside a chip: one chosen, one open on a list that scrolls.
    Dropdown,
    /// The command palette open over a screen at a desk's width: commands at
    /// the root, two of them opening lists of their own. Type to narrow it.
    Palette,
    /// A stack of toasts, one a job with its progress.
    Toasts,
    /// Two thousand cards, of which only those in view are drawn.
    Grid,
    /// Two hundred rows, of which only those in view are drawn.
    List,
    /// The whole shell at a phone's size: the bottom bar and phone insets.
    ShellPhone,
    /// The whole shell at a desk's size: the rail and no insets.
    ShellDesk,
    /// A scrolling form: three fields, an error under one, settings rows, and
    /// the field being edited scrolled under the app bar.
    Form,
    /// A note being written on a phone: a multi-line field, grown to its cap
    /// and scrolled inside, with the keyboard up.
    Notes,
    /// The same note at a desk's width, where the line is long and the room is
    /// not the constraint.
    NotesDesk,
}

/// The settings rows under the form: a label left, a value right, a rule.
const SETTINGS: [(&str, &str); 6] = [
    ("Email", "ada@example.com"),
    ("Time zone", "AEST · UTC+10"),
    ("Language", "English"),
    ("Currency", "AUD"),
    ("Notifications", "On"),
    ("Weekly summary", "Off"),
];

/// The note the text-area story edits: long enough to wrap, to cross a hard
/// newline and to outgrow the area's cap, so the capture shows the wrap, the
/// area's own scroll and the caret at the end.
const NOTE: &str = "\
The tide came in over the flats at four this afternoon, and the whole harbour \
turned the colour of pewter. We walked out to the point and back before the \
light went, and the wind dropped just as we turned for home.\n\
\n\
Things to do before Friday:\n\
- ring the yard about the mooring\n\
- collect the parcel from the post office\n\
- book the ferry for the fourteenth\n\
- measure the dinghy for a new cover\n\
\n\
The old cover has gone at the seams along the boom, so measure it properly this \
time and ask about the sail repair while you are there. The yard said they can \
take it any morning before ten.";

pub struct AppStory {
    view: AppView,
    keyboard: Keyboard,
    empty: TextField,
    filled: TextField,
    name: TextField,
    handle: TextField,
    city: TextField,
    body: TextArea,
    page: Page,
    frames: u32,
    chips: [bool; 6],
    dropdowns: [Dropdown; 2],
    palette: CommandPalette,
    picks: [Option<usize>; 2],
    toasts: Toasts,
    grid: ArtGrid,
    list: List,
    last: String,
    /// The copy story's presses: live, after a copy, after a refusal, and in
    /// the app's own face.
    copies: [CopyButton; 4],
    /// The story's own clock, for how long a press says what became of a copy.
    clock: f64,
}

impl AppStory {
    pub fn new(view: AppView) -> Self {
        let mut filled = TextField::new(2);
        let mut name = TextField::new(1);
        let mut handle = TextField::new(2);
        let mut city = TextField::new(3);
        let mut keyboard = Keyboard::new();
        filled.set(&keyboard, "stake1u8a9...0x3f");
        name.set(&keyboard, "Ada Lovelace");
        handle.set(&keyboard, "ada.l");
        city.set(&keyboard, "Bris");
        if view == AppView::Form {
            // The capture shows the handle being edited, in the face the canvas
            // draws: `mq-bundle --assets` stages `assets/` beside the page.
            keyboard.focus(2);
            keyboard.input_font("Noto Sans", "assets/NotoSans-Bold.ttf");
        }
        let mut body = TextArea::new(4);
        if matches!(view, AppView::Notes | AppView::NotesDesk) {
            // A note mid-sentence: the caret at the end, and the field is what
            // the keyboard is up for on the phone.
            name.set(&keyboard, "Harbour notes");
            body.set(&keyboard, NOTE);
            keyboard.focus(4);
            keyboard.input_font("Noto Sans", "assets/NotoSans-Bold.ttf");
        }
        let mut toasts = Toasts::new();
        if view == AppView::Toasts {
            toasts.push("Copied the policy id", Tone::Success);
            toasts.push("Listing data is two minutes old", Tone::Warning);
            toasts.job("names", "Naming wallets 12/40", Some(0.3));
            // Past their entrances, so a capture shows them whole.
            toasts.update(0.5);
        }
        Self {
            view,
            keyboard,
            empty: TextField::new(1),
            filled,
            name,
            handle,
            city,
            body,
            page: Page::new(),
            frames: 0,
            chips: [true, false, false, true, false, false],
            palette: CommandPalette::new(5),
            dropdowns: {
                // The second open, so a capture shows the menu.
                let mut open = Dropdown::new();
                open.open();
                [Dropdown::new(), open]
            },
            picks: [Some(1), Some(2)],
            toasts,
            grid: ArtGrid::new(),
            list: List::new(),
            last: String::new(),
            copies: [
                CopyButton::new("Copy address"),
                CopyButton::new("Copy address"),
                CopyButton::new("Copy address"),
                CopyButton::new("COPY CODE")
                    .labels("COPIED", "BLOCKED")
                    .variant(ButtonVariant::Tonal),
            ],
            clock: 0.0,
        }
    }

    /// The size this story is drawn for, in points: a phone's width, and the
    /// height its content needs. A `--no-chrome` capture is exactly this.
    pub fn canvas(&self) -> Vec2 {
        match self.view {
            AppView::Bar => vec2(PHONE_W, 380.0),
            AppView::Nav => vec2(PHONE_W, 560.0),
            AppView::Field => vec2(PHONE_W, 300.0),
            AppView::Copy => vec2(PHONE_W, 330.0),
            AppView::Chips => vec2(PHONE_W, 240.0),
            AppView::Dropdown => vec2(PHONE_W, 420.0),
            AppView::Palette => vec2(900.0, 600.0),
            AppView::Toasts => vec2(PHONE_W, 320.0),
            AppView::Grid => vec2(PHONE_W, 844.0),
            AppView::List => vec2(PHONE_W, 844.0),
            AppView::ShellPhone => vec2(PHONE_W, 844.0),
            AppView::ShellDesk => vec2(1280.0, 800.0),
            AppView::Form => vec2(PHONE_W, 844.0),
            AppView::Notes => vec2(PHONE_W, 844.0),
            AppView::NotesDesk => vec2(1280.0, 800.0),
        }
    }

    /// The whole shell at the story's canvas: the app bar, a scrolling body,
    /// and the navigation. `shell_layout` picks the rail on a wide canvas and
    /// the bottom bar on a phone, and the phone variant models its insets, so
    /// one body covers both compositions.
    fn shell(&mut self, p: &Painter, area: Rect, gesture: &Gesture, dt: f32) {
        let insets = if self.view == AppView::ShellPhone {
            Insets {
                top: 47.0,
                bottom: 34.0,
                ..Insets::default()
            }
        } else {
            Insets::default()
        };
        let layout = shell_layout(vec2(area.w, area.h), insets, true);
        let shift = |r: Rect| Rect::new(r.x + area.x, r.y + area.y, r.w, r.h);
        let c = p.theme.color;

        // The body: a grid of swatches, scrolling in its own viewport.
        let body = shift(layout.body);
        let input = ScrollInput::read(gesture.drag, Vec2::from(mouse_position()));
        let spec = GridSpec {
            min_cell: 150.0,
            ..GridSpec::default()
        };
        let geo = self.grid.update(body, &input, 2000, spec, dt);
        self.grid.draw(body, &geo, 2000, c.text_muted, |i, r| {
            let hue = (i as f32 * 0.618_034).fract();
            let ch = |o: f32| 0.5 + 0.38 * ((hue + o) * std::f32::consts::TAU).cos();
            fill_rounded(r, 14.0, c.bg_secondary);
            let art = Rect::new(r.x, r.y, r.w, r.w);
            fill_rounded(art, 14.0, Color::new(ch(0.0), ch(0.667), ch(0.333), 1.0));
            let cap = Rect::new(r.x + 10.0, art.bottom(), r.w - 20.0, r.h - r.w);
            let name = format!("Swatch #{i}");
            p.text_in(
                &name,
                cap,
                p.size(TextSize::Md),
                c.text_primary,
                Align::Start,
            );
        });

        let actions = [
            BarAction::Icon(Glyph::Search),
            BarAction::Chip {
                glyph: Some(Glyph::Wallet),
                label: "Connect",
            },
        ];
        let _ = AppBar::new("Collections")
            .subtitle("2,000 assets · 12 holders")
            .actions(&actions)
            .show(p, shift(layout.bar), shift(layout.bar_row));

        let items = [
            NavItem::new(Glyph::Grid, "Browse"),
            NavItem::new(Glyph::Dots, "Traits").locked(true),
            NavItem::new(Glyph::Tag, "Sell").locked(true),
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

    /// A form of fields and settings rows on a `Page`, scrolled so the field
    /// being edited sits under the app bar: the state the page's input is
    /// clipped to, with the field's error under it.
    fn form(&mut self, p: &Painter, area: Rect, gesture: &Gesture, dt: f32) {
        let insets = Insets {
            top: 47.0,
            bottom: 34.0,
            ..Insets::default()
        };
        let layout = shell_layout(vec2(area.w, area.h), insets, false);
        let shift = |r: Rect| Rect::new(r.x + area.x, r.y + area.y, r.w, r.h);
        let c = p.theme.color;
        let body = shift(layout.body);
        let (lx, w) = (body.x + 16.0, body.w - 32.0);

        // The story draws in window units, so the keyboard maps them directly:
        // `u = 1`, no stage origin.
        self.keyboard.begin_at(1.0, Vec2::ZERO);
        self.keyboard.clip(body);
        // The page learns its height as it draws once; place it where the
        // capture wants it after that.
        if self.frames < 2 {
            self.page.set(110.0);
        }
        let input = ScrollInput::read(gesture.drag, Vec2::from(mouse_position()));
        let (top, _) = self.page.begin(body, &input, None, dt);
        let mut y = top;

        with_clip(body, || {
            let label = |text: &str, y: f32| {
                p.text_in(
                    text,
                    Rect::new(lx, y, w, 18.0),
                    p.size(TextSize::Sm),
                    c.text_muted,
                    Align::Start,
                );
            };
            label("Name", y);
            y += 22.0;
            self.name.show(
                p,
                &mut self.keyboard,
                Rect::new(lx, y, w, FIELD_H),
                FieldKind::Text,
                "Your name",
            );
            y += FIELD_H + 16.0;

            label("Handle", y);
            y += 22.0;
            self.handle.show(
                p,
                &mut self.keyboard,
                Rect::new(lx, y, w, FIELD_H),
                FieldKind::Address,
                "ada.l",
            );
            y += FIELD_H + 6.0;
            p.text_in(
                "A handle is lowercase, with a dot.",
                Rect::new(lx, y, w, 16.0),
                p.size(TextSize::Xs),
                c.accent_red,
                Align::Start,
            );
            y += 22.0;

            label("Home city", y);
            y += 22.0;
            self.city.show(
                p,
                &mut self.keyboard,
                Rect::new(lx, y, w, FIELD_H),
                FieldKind::Search,
                "Search a city",
            );
            y += FIELD_H + 24.0;

            for i in 0..12 {
                let (name, value) = SETTINGS[i % SETTINGS.len()];
                let row = Rect::new(lx, y, w, 56.0);
                p.text_in(
                    name,
                    row,
                    p.size(TextSize::Md),
                    c.text_primary,
                    Align::Start,
                );
                p.text_in(value, row, p.size(TextSize::Sm), c.text_muted, Align::End);
                draw_line(lx, row.bottom(), lx + w, row.bottom(), 1.0, c.border);
                y += 56.0;
            }
        });

        self.page.end(top, y);
        self.keyboard.end();
        self.frames += 1;

        let _ = AppBar::new("Profile")
            .subtitle("Step 1 of 3")
            .leading(Leading::Back)
            .raised((self.page.offset() / 24.0).min(1.0))
            .show(p, shift(layout.bar), shift(layout.bar_row));
    }

    /// A note on a `Page`: a title, a multi-line body that outgrows its cap and
    /// scrolls inside, and the caret kept above the keyboard. The desk variant
    /// is the same screen at a reading column's width, with the rail.
    fn notes(&mut self, p: &Painter, area: Rect, gesture: &Gesture, dt: f32) {
        let desk = self.view == AppView::NotesDesk;
        let insets = if desk {
            Insets::default()
        } else {
            Insets {
                top: 47.0,
                bottom: 34.0,
                keyboard: 300.0,
                ..Insets::default()
            }
        };
        let layout = shell_layout(vec2(area.w, area.h), insets, true);
        let shift = |r: Rect| Rect::new(r.x + area.x, r.y + area.y, r.w, r.h);
        let c = p.theme.color;
        let body = shift(layout.body);
        let column = body.w.min(720.0);
        let (lx, w) = if desk {
            (body.x + (body.w - column) * 0.5, column)
        } else {
            (body.x + 16.0, body.w - 32.0)
        };

        self.keyboard.begin_at(1.0, Vec2::ZERO);
        self.keyboard.clip(body);
        let input = ScrollInput::read(gesture.drag, Vec2::from(mouse_position()));
        let (top, _) = self.page.begin(body, &input, None, dt);
        let mut y = top + 4.0;
        let mut caret = None;

        with_clip(body, || {
            p.text_in(
                "Notebook · draft",
                Rect::new(lx, y, w, 14.0),
                p.size(TextSize::Xs),
                c.text_muted,
                Align::Start,
            );
            y += 22.0;
            self.name.show(
                p,
                &mut self.keyboard,
                Rect::new(lx, y, w, FIELD_H),
                FieldKind::Text,
                "Title",
            );
            y += FIELD_H + 16.0;
            p.text_in(
                "Note",
                Rect::new(lx, y, w, 18.0),
                p.size(TextSize::Sm),
                c.text_muted,
                Align::Start,
            );
            y += 24.0;
            let reply = self.body.show(
                p,
                &mut self.keyboard,
                Rect::new(lx, y, w, 0.0),
                TextAreaSpec::new(FieldKind::Text, "Write a note…").max_len(2_000),
                &input,
                dt,
            );
            y += self.body.height() + 16.0;
            if reply.editing {
                caret = Some(self.body.caret_rect());
            }
        });

        self.page.end(top, y);
        // The caret was drawn at this frame's offset; the next `begin` moves
        // the page so it sits above the keyboard.
        if let Some(caret) = caret {
            self.page.reveal(body, caret, 0.0);
        }
        self.keyboard.end();

        let _ = AppBar::new("Notes")
            .subtitle("Draft · saved")
            .leading(Leading::Back)
            .raised((self.page.offset() / 24.0).min(1.0))
            .show(p, shift(layout.bar), shift(layout.bar_row));

        let items = [
            NavItem::new(Glyph::Home, "Home"),
            NavItem::new(Glyph::Grid, "Notes"),
            NavItem::new(Glyph::Search, "Search"),
            NavItem::new(Glyph::Person, "Profile"),
        ];
        match layout.nav {
            Some(NavPlace::Bottom { band, row }) => {
                let _ = bottom_nav(p, shift(band), shift(row), &items, 1);
            }
            Some(NavPlace::Rail(rail)) => {
                let _ = nav_rail(p, shift(rail), &items, 1);
            }
            None => {}
        }
    }

    pub fn draw(&mut self, p: &Painter, area: Rect, gesture: &Gesture, dt: f32) {
        let c = p.theme.color;
        let phone = Rect::new(area.x, area.y, PHONE_W.min(area.w), area.h.min(760.0));
        let label = |text: &str, y: f32| {
            let r = Rect::new(area.x, y, area.w, 18.0);
            p.text_in(text, r, p.size(TextSize::Sm), c.text_muted, Align::Start);
        };
        match self.view {
            AppView::Form => self.form(p, area, gesture, dt),
            AppView::Notes | AppView::NotesDesk => self.notes(p, area, gesture, dt),
            AppView::ShellPhone | AppView::ShellDesk => self.shell(p, area, gesture, dt),
            AppView::Bar => {
                let mut y = area.y;
                let filter = [
                    BarAction::Icon(Glyph::Search),
                    BarAction::Marked(Glyph::Filter),
                ];
                let wallet = [BarAction::Chip {
                    glyph: Some(Glyph::Wallet),
                    label: "2 wallets",
                }];
                let bars = [
                    (
                        "top level, a chip",
                        AppBar::new("Collections").actions(&wallet),
                        0.0,
                    ),
                    (
                        "inside a screen: back, a subtitle, a filter in force",
                        AppBar::new("Toolheads")
                            .subtitle("8,888 assets · 2,410 holders")
                            .leading(Leading::Back)
                            .actions(&filter),
                        0.0,
                    ),
                    (
                        "raised: content has scrolled under it, a long title cut",
                        AppBar::new("A collection whose name is far too long for a phone")
                            .leading(Leading::Back)
                            .actions(&filter),
                        1.0,
                    ),
                ];
                for (note, bar, raised) in bars {
                    label(note, y);
                    let band = Rect::new(area.x, y + 22.0, PHONE_W, 56.0);
                    stroke_rounded(band, 0.0, 1.0, c.border);
                    if let Some(hit) = bar.raised(raised).show(p, band, band) {
                        self.last = format!("{hit:?}");
                    }
                    y = band.bottom() + 24.0;
                }
                label(&format!("last tap: {}", self.last), y);
            }
            AppView::Nav => {
                let items = [
                    NavItem::new(Glyph::Grid, "Browse"),
                    NavItem::new(Glyph::Dots, "Traits").locked(true),
                    NavItem::new(Glyph::Tag, "Sell").locked(true),
                    NavItem::new(Glyph::Chart, "Market"),
                ];
                label("bottom bar, a phone (two need a wallet)", area.y);
                let row = Rect::new(area.x, area.y + 24.0, PHONE_W, 64.0);
                let band = Rect::new(row.x, row.y, row.w, 64.0 + 34.0);
                if let Some(i) = bottom_nav(p, band, row, &items, 0) {
                    self.last = items[i].label.to_string();
                }
                label("rail, anything wider", band.bottom() + 20.0);
                let rail = Rect::new(area.x, band.bottom() + 44.0, 88.0, 320.0);
                if let Some(i) = nav_rail(p, rail, &items, 3) {
                    self.last = items[i].label.to_string();
                }
                label(&format!("last tap: {}", self.last), rail.bottom() + 12.0);
            }
            AppView::Field => {
                self.keyboard.begin_at(1.0, Vec2::ZERO);
                let w = PHONE_W - 24.0;
                label("search, empty (click to type)", area.y);
                let a = Rect::new(area.x, area.y + 22.0, w, FIELD_H);
                let ra = self.empty.show(
                    p,
                    &mut self.keyboard,
                    a,
                    FieldKind::Search,
                    "Search by name",
                );
                label("an address, filled: the cross clears it", a.bottom() + 20.0);
                let b = Rect::new(area.x, a.bottom() + 42.0, w, FIELD_H);
                let rb = self.filled.show(
                    p,
                    &mut self.keyboard,
                    b,
                    FieldKind::Address,
                    "$handle, stake1… or 0x…",
                );
                self.keyboard.end();
                if ra.submitted || rb.submitted {
                    self.last = "submitted".to_string();
                }
                label(
                    &format!("editing: {} {}", self.keyboard.editing(), self.last),
                    b.bottom() + 20.0,
                );
            }
            AppView::Copy => {
                self.clock += f64::from(dt);
                let now = self.clock;
                // The two faces after a copy are held, so the story always shows them.
                self.copies[1].note(CopyOutcome::Copied, now);
                self.copies[2].note(CopyOutcome::Refused, now);
                self.keyboard.begin_at(1.0, Vec2::ZERO);
                let w = PHONE_W - 24.0;
                let row = |i: usize| Rect::new(area.x, area.y + 22.0 + i as f32 * 74.0, w, 44.0);
                label("live: tap to copy the address", area.y);
                if let Some(outcome) =
                    self.copies[0].show(p, &mut self.keyboard, row(0), ADDRESS, now)
                {
                    self.last = format!("{outcome:?}");
                }
                label("after the browser copied", row(1).y - 22.0);
                let _ = self.copies[1].show(p, &mut self.keyboard, row(1), ADDRESS, now);
                label("after the browser refused", row(2).y - 22.0);
                let _ = self.copies[2].show(p, &mut self.keyboard, row(2), ADDRESS, now);
                label("beside a code, tonal", row(3).y - 22.0);
                let code = Rect::new(area.x, row(3).y, 160.0, 44.0);
                p.mono_in(
                    "K7QX-4MN2",
                    code,
                    p.size(TextSize::Lg),
                    c.text_primary,
                    Align::Start,
                );
                let press = Rect::new(code.right() + 8.0, row(3).y, 130.0, 44.0);
                if let Some(outcome) =
                    self.copies[3].show(p, &mut self.keyboard, press, "K7QX-4MN2", now)
                {
                    self.last = format!("{outcome:?}");
                }
                self.keyboard.end();
                label(&format!("last: {}", self.last), row(3).bottom() + 16.0);
            }
            AppView::Chips => {
                let names = [
                    "Listed",
                    "Best deals",
                    "Owned",
                    "Rare first",
                    "Pixel",
                    "1/1s",
                ];
                let counts = ["412", "38", "", "", "1,204", "12"];
                let chips: Vec<Chip> = names
                    .iter()
                    .zip(counts)
                    .zip(self.chips)
                    .map(|((n, k), on)| {
                        let chip = Chip::new(n, on);
                        if k.is_empty() { chip } else { chip.count(k) }
                    })
                    .collect();
                label(
                    "wrapping at a phone's width, not scrolling sideways",
                    area.y,
                );
                let row = chip_row(p, vec2(area.x, area.y + 26.0), PHONE_W - 24.0, &chips);
                if let Some(i) = row.tapped {
                    self.chips[i] = !self.chips[i];
                }
                label(
                    &format!("rows {:.0} high", row.height),
                    area.y + 40.0 + row.height,
                );
            }
            AppView::Palette => {
                // A story keeps it up: open from the first frame, and again
                // after a choice or Escape closes it.
                if !self.palette.is_open() {
                    self.palette.open(&mut self.keyboard);
                }
                // A screen to open it over: a list it dims, and takes the taps of.
                let stage = Rect::new(area.x, area.y, 900.0, 600.0);
                fill_rounded(stage, 0.0, c.bg_primary);
                for (i, name) in COLLECTIONS.iter().enumerate() {
                    let r = Rect::new(
                        stage.x + 32.0,
                        stage.y + 24.0 + i as f32 * 44.0,
                        400.0,
                        36.0,
                    );
                    p.text_in(
                        name,
                        r,
                        p.size(TextSize::Md),
                        c.text_secondary,
                        Align::Start,
                    );
                }
                // The rows for the path the palette is on, as an app answers it.
                let rows = match self.palette.path().as_slice() {
                    [] => {
                        let root = [
                            PaletteRow::branch("goto", "Go to collection")
                                .subtitle("12 collections"),
                            PaletteRow::branch("filter", "Filter by trait")
                                .subtitle("Browse and Sell"),
                            PaletteRow::leaf("clear", "Clear the trait filter"),
                            PaletteRow::leaf("market", "Open Market").subtitle("Perps"),
                            PaletteRow::leaf("holders", "Open Holders").subtitle("Perps"),
                            PaletteRow::leaf("wallets", "Manage wallets"),
                        ];
                        let mut rows = rank_rows(&root, self.palette.query(), 9);
                        if !self.palette.query().trim().is_empty() {
                            rows.extend(rank_rows(&collection_rows(), self.palette.query(), 3));
                        }
                        rows
                    }
                    ["goto"] => rank_rows(&collection_rows(), self.palette.query(), 12),
                    ["filter"] => {
                        let traits: Vec<PaletteRow> = [
                            ("Hands", "Basketball"),
                            ("Hands", "Poor Derpling"),
                            ("Background", "Amethyst"),
                            ("Clothes", "David Jacket"),
                            ("Special", "Bubble Show"),
                        ]
                        .iter()
                        .map(|(c, v)| PaletteRow::leaf(format!("{c}:{v}"), *v).subtitle(*c))
                        .collect();
                        rank_rows(&traits, self.palette.query(), 12)
                    }
                    _ => Vec::new(),
                };
                let placeholder = match self.palette.path().as_slice() {
                    [] => "Go to a collection, or run something…",
                    ["goto"] => "Collection name…",
                    _ => "Trait value…",
                };
                let input = ScrollInput::read(gesture.drag, Vec2::from(mouse_position()));
                self.keyboard.begin_at(1.0, Vec2::ZERO);
                if let PaletteAction::Invoke { id, path } =
                    self.palette
                        .show(p, &mut self.keyboard, &input, stage, &rows, placeholder, dt)
                {
                    self.last = match path.is_empty() {
                        true => id,
                        false => format!("{} › {id}", path.join(" › ")),
                    };
                }
                self.keyboard.end();
                if !self.last.is_empty() {
                    label(&format!("chose: {}", self.last), stage.bottom() - 28.0);
                }
            }
            AppView::Dropdown => {
                // Beside a chip, as a screen's controls sit; the second is
                // open on a list longer than its menu, which scrolls.
                let input = ScrollInput::read(gesture.drag, Vec2::from(mouse_position()));
                label("a short list, chosen", area.y);
                let short = ["Not grouped", "Background", "Body", "Hands"];
                let long = [
                    "Rarest first",
                    "Most common first",
                    "Cheapest listed",
                    "Dearest listed",
                    "Newest sale",
                    "Oldest held",
                    "Name A to Z",
                    "Name Z to A",
                    "Most traits",
                    "Fewest traits",
                ];
                let chip = [Chip::new("Traits · 2", true).glyph(Glyph::Filter)];
                let at = vec2(area.x, area.y + 24.0);
                let x = chip_layout(p, at, PHONE_W, &chip).0[0].right() + 8.0;
                chip_row(p, at, PHONE_W, &chip);
                let first = match self.picks[0] {
                    Some(0) | None => "Group by trait".to_string(),
                    Some(i) => format!("By {}", short[i]),
                };
                let w = Dropdown::trigger_width(p, &first, Some(Glyph::Sort));
                let a = Rect::new(x, area.y + 24.0, w, CHIP_H);
                self.dropdowns[0].trigger(p, a, &first, Some(Glyph::Sort));
                label("a long list, open: it scrolls", a.bottom() + 24.0);
                let second = long[self.picks[1].unwrap_or(0)];
                let w = Dropdown::trigger_width(p, second, Some(Glyph::Sort));
                let b = Rect::new(area.x, a.bottom() + 48.0, w, CHIP_H);
                self.dropdowns[1].trigger(p, b, second, Some(Glyph::Sort));
                let bounds = Rect::new(area.x - 12.0, area.y, PHONE_W, self.canvas().y - area.y);
                if let Some(i) =
                    self.dropdowns[0].menu(p, &input, bounds, &short, self.picks[0], dt)
                {
                    self.picks[0] = Some(i);
                }
                if let Some(i) = self.dropdowns[1].menu(p, &input, bounds, &long, self.picks[1], dt)
                {
                    self.picks[1] = Some(i);
                }
            }
            AppView::Toasts => {
                self.toasts.update(dt);
                fill_rounded(phone, 18.0, c.bg_primary);
                stroke_rounded(phone, 18.0, 1.0, c.border);
                self.toasts.show(p, phone.x, phone.w, phone.bottom() - 16.0);
            }
            AppView::Grid => {
                stroke_rounded(phone, 0.0, 1.0, c.border);
                let count = 2000;
                let spec = GridSpec {
                    min_cell: 160.0,
                    ..GridSpec::default()
                };
                let input = ScrollInput::read(gesture.drag, Vec2::from(mouse_position()));
                let geo = self.grid.update(phone, &input, count, spec, dt);
                let shown = self.grid.visible(phone, &geo, count, 0);
                self.grid.draw(phone, &geo, count, c.text_muted, |i, r| {
                    let hue = (i as f32 * 0.618_034).fract();
                    let ch = |o: f32| 0.5 + 0.38 * ((hue + o) * std::f32::consts::TAU).cos();
                    fill_rounded(r, 14.0, c.bg_secondary);
                    let art = Rect::new(r.x, r.y, r.w, r.w);
                    fill_rounded(art, 14.0, Color::new(ch(0.0), ch(0.667), ch(0.333), 1.0));
                    let cap = Rect::new(r.x + 10.0, art.bottom(), r.w - 20.0, r.h - r.w);
                    let name = format!("Swatch #{i}");
                    p.text_in(
                        &name,
                        cap,
                        p.size(TextSize::Md),
                        c.text_primary,
                        Align::Start,
                    );
                });
                let note = format!(
                    "{} of {count} cards drawn this frame",
                    shown.end - shown.start
                );
                label(&note, phone.bottom() + 8.0);
            }
            AppView::List => {
                stroke_rounded(phone, 0.0, 1.0, c.border);
                let count = 240;
                let spec = ListSpec {
                    header: 34.0,
                    ..ListSpec::default()
                };
                let input = ScrollInput::read(gesture.drag, Vec2::from(mouse_position()));
                let geo = self.list.update(phone, &input, count, spec, dt);
                let header = self.list.header(phone, spec);
                let heading = Rect::new(header.x + 16.0, header.y, header.w - 32.0, header.h);
                with_clip(phone, || {
                    let title = format!("{count} traits");
                    p.text_in(
                        &title,
                        heading,
                        p.size(TextSize::Sm),
                        c.text_muted,
                        Align::Start,
                    );
                });
                self.list.draw(phone, &geo, count, c.text_muted, |i, r| {
                    let row = Rect::new(r.x + 16.0, r.y, r.w - 32.0, r.h);
                    let name = format!("Trait · {:02}", i + 1);
                    let value = format!("{}%", (i * 37) % 100);
                    p.text_in(
                        &name,
                        row,
                        p.size(TextSize::Md),
                        c.text_primary,
                        Align::Start,
                    );
                    p.text_in(&value, row, p.size(TextSize::Sm), c.text_muted, Align::End);
                    draw_line(
                        row.x,
                        row.bottom(),
                        row.right(),
                        row.bottom(),
                        1.0,
                        c.border,
                    );
                });
                let shown = self.list.visible(phone, &geo, count, 0);
                let note = format!(
                    "{} of {count} rows drawn this frame",
                    shown.end - shown.start
                );
                label(&note, phone.bottom() + 8.0);
            }
        }
    }
}
