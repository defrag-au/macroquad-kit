//! `TextField` — a single-line field the reader types into, with the phone's
//! own keyboard: its autocorrect, its paste, its IME and its Search key.
//!
//! On the web the canvas cannot take text, so while a field is being edited a
//! real `<input>` sits exactly over the field's text box (the app shell's page
//! script, stamped as `gamekit-app-shell.js`): the
//! canvas draws the field's chrome around it, and the page draws the text and
//! the caret. A phone opens its keyboard only for a focus a tap made, so the
//! field names its box to the page every frame, and the page focuses the input
//! from inside the tap's own handler. Natively the field reads the keyboard
//! itself, so an app is driven, captured and tested with no browser.
//!
//! One [`Keyboard`] per app, around the frame's fields:
//!
//! ```ignore
//! self.keyboard.begin(frame);
//! let reply = self.search.show(&p, &mut self.keyboard, rect, FieldKind::Search, "Search by name");
//! if reply.changed { self.refilter(); }
//! self.keyboard.end();
//! ```
//!
//! While editing, the page's input owns the text; the field reads it back each
//! frame. [`TextField::set`] replaces it on purpose (a clear button, a value
//! restored from the route).
//!
//! [`crate::TextArea`] edits through this same [`Keyboard`] and page element:
//! it names itself multi-line, the page draws a `<textarea>`, and the arrows,
//! Home and End, Delete, selection and clipboard chords the keyboard carries
//! drive its caret.

use macroquad::prelude::*;
// The exact disc: an explicit import shadows the prelude's twenty-sided one.
use macroquad_gamekit::Frame;
use macroquad_gamekit::clip::with_clip;
use macroquad_widgets::draw_circle;
use macroquad_widgets::{Align, Painter, fill_rounded, stroke_rounded};
use ui_theme::TextSize;

use crate::glyph::{Glyph, draw_glyph};

/// What the field holds, which sets the phone's keyboard up for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldKind {
    /// Prose: capitals and autocorrect as the phone sees fit.
    Text,
    /// A search: a lens in the field, and the keyboard's key says Search.
    Search,
    /// An address, a handle or an id: no capitals, no autocorrect.
    Address,
}

impl FieldKind {
    /// The code the app shell's page script reads.
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    pub(crate) fn code(self) -> u32 {
        match self {
            FieldKind::Text => 0,
            FieldKind::Search => 1,
            FieldKind::Address => 2,
        }
    }
}

/// What a page button does when the browser hands it a tap.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PageAction<'a> {
    /// Put the text on the clipboard.
    Copy(&'a str),
}

impl PageAction<'_> {
    /// The kind as the page script numbers it, and what it carries.
    #[cfg_attr(not(any(target_arch = "wasm32", test)), allow(dead_code))]
    pub(crate) fn wire(&self) -> (u32, &str) {
        match self {
            PageAction::Copy(text) => (1, text),
        }
    }
}

/// What became of a page button's taps since last frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct PageReply {
    /// The browser did it.
    pub done: bool,
    /// The browser refused it.
    pub refused: bool,
}

/// What happened to a field this frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FieldReply {
    /// The text is different from last frame's.
    pub changed: bool,
    /// The reader pressed Enter (the keyboard's Search or Done).
    pub submitted: bool,
    /// The field is being edited.
    pub editing: bool,
}

#[cfg(target_arch = "wasm32")]
pub(crate) mod page {
    use sapp_jsutils::JsObject;

    #[link(wasm_import_module = "env")]
    unsafe extern "C" {
        fn app_input_zones_clear();
        fn app_input_clip(x0: f32, y0: f32, x1: f32, y1: f32);
        #[allow(clippy::too_many_arguments)]
        fn app_input_zone(
            id: u32,
            x0: f32,
            y0: f32,
            x1: f32,
            y1: f32,
            value: JsObject,
            placeholder: JsObject,
            kind: u32,
            font: f32,
            color: JsObject,
            multiline: u32,
            max_len: u32,
        );
        fn app_input_zones_done();
        fn app_input_focused() -> i32;
        fn app_input_value() -> JsObject;
        fn app_input_set(value: JsObject);
        fn app_input_submits() -> u32;
        fn app_input_keys() -> u32;
        fn app_input_blur();
        fn app_input_focus(id: u32);
        fn app_input_font(family: JsObject, url: JsObject);
        fn app_input_caret() -> f32;
        fn app_input_anchor() -> f32;
        fn app_input_scroll() -> f32;
        fn app_buttons_clear();
        #[allow(clippy::too_many_arguments)]
        fn app_button(id: u32, x0: f32, y0: f32, x1: f32, y1: f32, kind: u32, payload: JsObject);
        fn app_buttons_done();
        fn app_button_done(id: u32) -> u32;
        fn app_button_refused(id: u32) -> u32;
    }

    pub fn buttons_clear() {
        unsafe { app_buttons_clear() }
    }

    pub fn page_button(id: u32, frac: [f32; 4], action: super::PageAction<'_>) {
        let [x0, y0, x1, y1] = frac;
        let (kind, payload) = action.wire();
        unsafe { app_button(id, x0, y0, x1, y1, kind, JsObject::string(payload)) }
    }

    pub fn buttons_done() {
        unsafe { app_buttons_done() }
    }

    /// Button `id`'s taps so far: the browser did the action, it refused it.
    pub fn page_button_counts(id: u32) -> (u32, u32) {
        unsafe { (app_button_done(id), app_button_refused(id)) }
    }

    pub fn clear() {
        unsafe { app_input_zones_clear() }
    }

    pub fn clip(frac: [f32; 4]) {
        let [x0, y0, x1, y1] = frac;
        unsafe { app_input_clip(x0, y0, x1, y1) }
    }

    pub struct Zone<'a> {
        pub id: u32,
        pub frac: [f32; 4],
        pub value: &'a str,
        pub placeholder: &'a str,
        pub kind: u32,
        pub font: f32,
        pub color: &'a str,
        /// The field takes several lines: the page draws a `<textarea>`.
        pub multiline: bool,
        /// The most characters it takes, or 0 for no limit.
        pub max_len: u32,
    }

    pub fn zone(z: Zone) {
        let [x0, y0, x1, y1] = z.frac;
        unsafe {
            app_input_zone(
                z.id,
                x0,
                y0,
                x1,
                y1,
                JsObject::string(z.value),
                JsObject::string(z.placeholder),
                z.kind,
                z.font,
                JsObject::string(z.color),
                z.multiline as u32,
                z.max_len,
            )
        }
    }

    pub fn done() {
        unsafe { app_input_zones_done() }
    }

    pub fn focused() -> Option<u32> {
        u32::try_from(unsafe { app_input_focused() }).ok()
    }

    pub fn value() -> String {
        let mut s = String::new();
        unsafe { app_input_value() }.to_string(&mut s);
        s
    }

    pub fn set(value: &str) {
        unsafe { app_input_set(JsObject::string(value)) }
    }

    pub fn submits() -> u32 {
        unsafe { app_input_submits() }
    }

    /// The field's list-key counters, packed eight bits each: up, down,
    /// escape, the palette chord.
    pub fn keys() -> u32 {
        unsafe { app_input_keys() }
    }

    pub fn blur() {
        unsafe { app_input_blur() }
    }

    pub fn focus(id: u32) {
        unsafe { app_input_focus(id) }
    }

    pub fn font(family: &str, url: &str) {
        unsafe { app_input_font(JsObject::string(family), JsObject::string(url)) }
    }

    /// The caret in the field's text, in UTF-16 units, or -1 when there is no
    /// input. The app's model stores byte offsets; `TextArea` converts.
    pub fn caret() -> f32 {
        unsafe { app_input_caret() }
    }

    /// The selection's other end, in UTF-16 units, or -1.
    pub fn anchor() -> f32 {
        unsafe { app_input_anchor() }
    }

    /// How far a `<textarea>` has scrolled inside its box, in CSS pixels.
    pub fn scroll_top() -> f32 {
        unsafe { app_input_scroll() }
    }
}

/// The app's one keyboard: which field is being edited, and this frame's
/// keys. See the [module docs](self).
#[derive(Debug, Default)]
pub struct Keyboard {
    /// The field being edited this frame.
    pub(crate) focused: Option<u32>,
    /// The field that was being edited last frame: an Enter is its.
    pub(crate) was_focused: Option<u32>,
    /// Enter was pressed since last frame.
    pub(crate) submitted: bool,
    /// Window points per stage unit, and the stage's origin in the window:
    /// how a field's rect becomes a box on the page.
    u: f32,
    origin: Vec2,
    /// The face the page's input draws in, and the URL it fetches.
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    page_font: Option<(String, String)>,
    /// The page has been told the face.
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    font_sent: bool,
    /// The rect the fields are drawn in, for the page's input clip.
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    clip: Option<Rect>,
    #[cfg(target_arch = "wasm32")]
    seen_submits: u32,
    /// The page's list-key counters as last read.
    #[cfg(target_arch = "wasm32")]
    seen_keys: u32,
    /// This frame's list keys, wherever they were pressed.
    list_keys: ListKeys,
    /// Each page button's counts as last read: `(id, done, refused)`.
    #[cfg(target_arch = "wasm32")]
    seen_buttons: Vec<(u32, u32, u32)>,
    /// Native: this frame's typing.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) typed: Typed,
}

/// This frame's keys for a list under a field (a command palette's): moving
/// its highlight, backing out, and the palette's own chord. Pressed in the
/// field or on the canvas alike, on the web as natively: a page's input keeps
/// keys from the canvas, so the page counts these for the app.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ListKeys {
    pub up: bool,
    pub down: bool,
    pub escape: bool,
    /// ⌘K or Ctrl-K.
    pub palette: bool,
}

/// Native: what the keyboard did this frame. Edges, so a field reads each once:
/// a single-line field takes only the typing, a text area the movement and
/// selection too.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Default)]
pub(crate) struct Typed {
    pub(crate) text: String,
    pub(crate) backspaces: u32,
    pub(crate) escape: bool,
    /// Enter without a command key: a text area's newline.
    pub(crate) enter: bool,
    /// Enter with Ctrl or Cmd: a text area's submit.
    pub(crate) submit: bool,
    /// Delete forward, as opposed to the backspace.
    pub(crate) delete: bool,
    pub(crate) left: bool,
    pub(crate) right: bool,
    pub(crate) up: bool,
    pub(crate) down: bool,
    pub(crate) home: bool,
    pub(crate) end: bool,
    /// A shift is held: a move extends the selection.
    pub(crate) shift: bool,
    pub(crate) select_all: bool,
    pub(crate) copy: bool,
    pub(crate) cut: bool,
    /// Ctrl/Cmd+V's clipboard, inserted at the caret by a text area.
    pub(crate) paste: Option<String>,
}

impl Keyboard {
    pub fn new() -> Self {
        Self {
            u: 1.0,
            #[cfg(target_arch = "wasm32")]
            seen_submits: page::submits(),
            #[cfg(target_arch = "wasm32")]
            seen_keys: page::keys(),
            ..Self::default()
        }
    }

    /// This frame's list keys: see [`ListKeys`].
    pub fn list_keys(&self) -> ListKeys {
        self.list_keys
    }

    /// Call once a frame, before drawing any field.
    pub fn begin(&mut self, frame: &Frame) {
        self.begin_at(frame.viewport.u, frame.origin);
    }

    /// [`Keyboard::begin`] for a host with no gamekit frame (the storybook):
    /// `u` window points per unit the fields are drawn in, and where that
    /// space's origin sits in the window.
    pub fn begin_at(&mut self, u: f32, origin: Vec2) {
        self.u = u;
        self.origin = origin;
        self.was_focused = self.focused;
        self.clip = None;
        // On the canvas (no field focused, or natively everywhere) the keys
        // are macroquad's; a web page's field counts its own (below).
        self.list_keys = ListKeys {
            up: is_key_pressed(KeyCode::Up),
            down: is_key_pressed(KeyCode::Down),
            escape: is_key_pressed(KeyCode::Escape),
            // On the web the page alone counts the chord, wherever the focus
            // is: miniquad does not see a Mac's Cmd key held, and counting
            // Ctrl-K twice would toggle the palette straight back.
            palette: cfg!(not(target_arch = "wasm32")) && {
                let command = is_key_down(KeyCode::LeftControl)
                    || is_key_down(KeyCode::RightControl)
                    || is_key_down(KeyCode::LeftSuper)
                    || is_key_down(KeyCode::RightSuper);
                command && is_key_pressed(KeyCode::K)
            },
        };
        #[cfg(target_arch = "wasm32")]
        {
            if !self.font_sent
                && let Some((family, url)) = &self.page_font
            {
                page::font(family, url);
                self.font_sent = true;
            }
            page::clear();
            page::buttons_clear();
            self.focused = page::focused();
            let submits = page::submits();
            self.submitted = submits != self.seen_submits;
            self.seen_submits = submits;
            let keys = page::keys();
            let moved = |shift: u32| (keys >> shift) & 0xff != (self.seen_keys >> shift) & 0xff;
            self.list_keys.up |= moved(0);
            self.list_keys.down |= moved(8);
            self.list_keys.escape |= moved(16);
            self.list_keys.palette |= moved(24);
            self.seen_keys = keys;
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.typed = Typed::default();
            self.submitted = false;
            while let Some(ch) = get_char_pressed() {
                if !ch.is_control() {
                    self.typed.text.push(ch);
                }
            }
            if is_key_pressed(KeyCode::Backspace) {
                self.typed.backspaces += 1;
            }
            self.typed.delete = is_key_pressed(KeyCode::Delete);
            self.typed.left = is_key_pressed(KeyCode::Left);
            self.typed.right = is_key_pressed(KeyCode::Right);
            self.typed.up = is_key_pressed(KeyCode::Up);
            self.typed.down = is_key_pressed(KeyCode::Down);
            self.typed.home = is_key_pressed(KeyCode::Home);
            self.typed.end = is_key_pressed(KeyCode::End);
            self.typed.shift = is_key_down(KeyCode::LeftShift) || is_key_down(KeyCode::RightShift);
            let enter = is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::KpEnter);
            let command = is_key_down(KeyCode::LeftControl)
                || is_key_down(KeyCode::RightControl)
                || is_key_down(KeyCode::LeftSuper)
                || is_key_down(KeyCode::RightSuper);
            // A single-line field submits on Enter; a text area takes Enter as
            // a newline and Ctrl/Cmd+Enter as the submit.
            self.submitted = enter;
            self.typed.enter = enter && !command;
            self.typed.submit = enter && command;
            self.typed.escape = is_key_pressed(KeyCode::Escape);
            if command {
                let chord = |text: &mut String, c: char| {
                    text.retain(|ch| ch != c && ch != c.to_ascii_uppercase());
                };
                // The letter a chord typed is not text.
                if is_key_pressed(KeyCode::A) {
                    self.typed.select_all = true;
                    chord(&mut self.typed.text, 'a');
                }
                if is_key_pressed(KeyCode::C) {
                    self.typed.copy = true;
                    chord(&mut self.typed.text, 'c');
                }
                if is_key_pressed(KeyCode::X) {
                    self.typed.cut = true;
                    chord(&mut self.typed.text, 'x');
                }
                if is_key_pressed(KeyCode::V) {
                    chord(&mut self.typed.text, 'v');
                    self.typed.paste = macroquad::miniquad::window::clipboard_get()
                        .map(|pasted| pasted.chars().filter(|c| !c.is_control()).collect());
                }
            }
        }
    }

    /// Call once a frame, after the last field.
    pub fn end(&mut self) {
        #[cfg(target_arch = "wasm32")]
        {
            let frac = match self.clip {
                Some(rect) => self.fractions(rect),
                None => [0.0, 0.0, 1.0, 1.0],
            };
            page::clip(frac);
            page::done();
            page::buttons_done();
        }
        // A phone opens its soft keyboard for a field that has the focus and
        // puts it away when none has. Every platform that has one gets this;
        // a desktop's keyboard is always there.
        #[cfg(target_os = "android")]
        if self.focused != self.was_focused {
            macroquad::miniquad::window::show_keyboard(self.focused.is_some());
        }
    }

    /// The rect the fields are drawn in — the body a screen clips to.
    ///
    /// The page clips its `<input>` to it, so a field scrolled under the app
    /// bar or off the page is cut exactly as the canvas cuts the field, rather
    /// than floating over the chrome. Call it once a frame after
    /// [`Keyboard::begin`] and before the fields; the default is the whole
    /// stage. The app bar and the navigation are outside it.
    pub fn clip(&mut self, rect: Rect) {
        self.clip = Some(rect);
    }

    /// Whether any field is being edited: a screen keeps its own key
    /// bindings off while one is.
    pub fn editing(&self) -> bool {
        self.focused.is_some()
    }

    /// The face the page's `<input>` draws in, and where it fetches it.
    ///
    /// The canvas draws a font from bytes the page cannot see, so while a
    /// field is edited the browser's input would otherwise change face and
    /// weight under the reader's eyes. Name the same face and a URL the page
    /// can fetch it from — `mq-bundle --assets <dir>` stages a directory at
    /// `assets/` beside the page — and the input uses it. A relative URL is
    /// resolved against the page, so it works under `--base` too. Call once,
    /// before the first field is drawn; natively it changes nothing.
    pub fn input_font(&mut self, family: &str, url: &str) {
        self.page_font = Some((family.to_owned(), url.to_owned()));
    }

    /// Focus the field `id`, as a tap would.
    ///
    /// On the web the page focuses its input as soon as the field is drawn;
    /// natively the field is edited from this frame. A capture plan can use
    /// it, through the app's own `setup` lines, to show a field being edited
    /// and the keyboard-open layout around it.
    pub fn focus(&mut self, id: u32) {
        #[cfg(target_arch = "wasm32")]
        page::focus(id);
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.focused = Some(id);
        }
    }

    /// A page button over `rect` this frame: a real, invisible element the
    /// page lays over what the canvas drew there, so the tap lands on it and
    /// its `action` runs inside the browser's own handler for that tap. `id`
    /// is the widget's (see [`crate::page_button::next_id`]); `clicked` is the
    /// canvas's own press, which only arrives natively, where there is no
    /// page and the action runs here instead. Call it between
    /// [`Keyboard::begin`] and [`Keyboard::end`] every frame the button is
    /// drawn; a frame that does not call it removes the element.
    pub(crate) fn page_button(
        &mut self,
        id: u32,
        rect: Rect,
        action: PageAction<'_>,
        clicked: bool,
    ) -> PageReply {
        #[cfg(target_arch = "wasm32")]
        {
            let _ = clicked;
            page::page_button(id, self.fractions(rect), action);
            // The element is the button for a screen reader and the keyboard too: no press
            // button over it as well.
            macroquad_text::dom::handled(rect);
            let (done, refused) = page::page_button_counts(id);
            let seen = match self.seen_buttons.iter_mut().find(|(seen, ..)| *seen == id) {
                Some(seen) => seen,
                None => {
                    self.seen_buttons.push((id, done, refused));
                    return PageReply::default();
                }
            };
            let reply = PageReply {
                done: done != seen.1,
                refused: refused != seen.2,
            };
            *seen = (id, done, refused);
            reply
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let _ = (id, rect);
            if clicked {
                match action {
                    PageAction::Copy(text) => macroquad::miniquad::window::clipboard_set(text),
                }
            }
            PageReply {
                done: clicked,
                refused: false,
            }
        }
    }

    /// Stop editing, and put the phone's keyboard away.
    pub fn dismiss(&mut self) {
        #[cfg(target_arch = "wasm32")]
        page::blur();
        self.focused = None;
    }

    /// Window points per unit the fields are drawn in: what a point size is in
    /// CSS pixels on the page.
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    pub(crate) fn unit(&self) -> f32 {
        self.u
    }

    /// `rect` (stage units) as fractions of the canvas, as the page places
    /// its input.
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    pub(crate) fn fractions(&self, rect: Rect) -> [f32; 4] {
        let screen = vec2(screen_width(), screen_height()).max(Vec2::ONE);
        let a = (rect.point() * self.u + self.origin) / screen;
        let b = ((rect.point() + rect.size()) * self.u + self.origin) / screen;
        [a.x, a.y, b.x, b.y]
    }
}

/// See the [module docs](self).
#[derive(Clone, Debug, Default)]
pub struct TextField {
    id: u32,
    value: String,
}

/// The field's height, in points: a finger's minimum.
pub const FIELD_H: f32 = 44.0;

impl TextField {
    /// A field known to the page as `id`: unique among the fields on screen
    /// at once.
    pub fn new(id: u32) -> Self {
        Self {
            id,
            value: String::new(),
        }
    }

    pub fn value(&self) -> &str {
        &self.value
    }

    /// The id the page knows the field by.
    pub fn id(&self) -> u32 {
        self.id
    }

    /// Replace the text, including under the reader's fingers if the field is
    /// being edited.
    pub fn set(&mut self, keyboard: &Keyboard, value: &str) {
        self.value = value.to_string();
        if keyboard.focused == Some(self.id) {
            #[cfg(target_arch = "wasm32")]
            page::set(value);
        }
    }

    /// Draw the field in `rect` and take this frame's typing.
    pub fn show(
        &mut self,
        p: &Painter,
        keyboard: &mut Keyboard,
        rect: Rect,
        kind: FieldKind,
        placeholder: &str,
    ) -> FieldReply {
        let c = &p.theme.color;
        let before = self.value.clone();
        let size = p.size(TextSize::Md);
        let leading = matches!(kind, FieldKind::Search);
        let clear = !self.value.is_empty();
        let text_x = rect.x + if leading { 40.0 } else { 14.0 };
        let text_right = rect.right() - if clear { 40.0 } else { 14.0 };
        let text_box = Rect::new(text_x, rect.y, (text_right - text_x).max(0.0), rect.h);
        let clear_box = Rect::new(rect.right() - 40.0, rect.y, 40.0, rect.h);

        // The tap: the clear button, a tap in the field, or one outside it.
        let mut reply = FieldReply::default();
        if clear && p.tapped(clear_box) {
            self.set(keyboard, "");
        } else if let Some(tap) = p.tap {
            let inside = rect.contains(tap);
            if inside && keyboard.focused != Some(self.id) {
                // On the web the page has already focused its input, from the
                // same tap; natively this is the focus.
                #[cfg(not(target_arch = "wasm32"))]
                {
                    keyboard.focused = Some(self.id);
                }
            } else if !inside && keyboard.focused == Some(self.id) {
                keyboard.dismiss();
            }
        }

        let editing = keyboard.focused == Some(self.id);
        if editing {
            #[cfg(target_arch = "wasm32")]
            {
                self.value = page::value();
            }
            #[cfg(not(target_arch = "wasm32"))]
            {
                for _ in 0..keyboard.typed.backspaces {
                    self.value.pop();
                }
                self.value.push_str(&keyboard.typed.text);
                if let Some(paste) = &keyboard.typed.paste {
                    self.value.push_str(paste);
                }
                if keyboard.typed.escape {
                    keyboard.focused = None;
                }
            }
        }
        if keyboard.submitted && keyboard.was_focused == Some(self.id) {
            reply.submitted = true;
            #[cfg(not(target_arch = "wasm32"))]
            {
                keyboard.focused = None;
            }
        }
        let editing = keyboard.focused == Some(self.id);
        reply.editing = editing;
        reply.changed = self.value != before;

        // Under a modal the page's `<input>` would sit over it and take its taps (a cart's
        // Clear all, over a search field): the field is drawn, but has no input there.
        #[cfg(target_arch = "wasm32")]
        if p.pressable() {
            page::zone(page::Zone {
                id: self.id,
                frac: keyboard.fractions(text_box),
                value: &self.value,
                placeholder,
                kind: kind.code(),
                font: size * keyboard.u,
                color: &crate::css_rgba(c.text_primary),
                multiline: false,
                max_len: 0,
            });
        }

        // The chrome.
        fill_rounded(rect, 12.0, c.bg_secondary);
        if editing {
            stroke_rounded(rect, 12.0, 1.5, c.accent);
        } else {
            stroke_rounded(rect, 12.0, 1.0, c.border);
        }
        if leading {
            let g = Rect::new(rect.x + 12.0, rect.center().y - 9.0, 18.0, 18.0);
            draw_glyph(Glyph::Search, g, c.text_muted);
        }
        if !self.value.is_empty() {
            let g = Rect::new(
                clear_box.center().x - 8.0,
                clear_box.center().y - 8.0,
                16.0,
                16.0,
            );
            draw_circle(g.center().x, g.center().y, 11.0, c.bg_highlight);
            draw_glyph(Glyph::Close, g, c.text_secondary);
        }

        // The text. On the web, while editing, the page's input draws it.
        let page_draws = cfg!(target_arch = "wasm32") && editing;
        if !page_draws {
            if self.value.is_empty() {
                if !editing {
                    let hint = p.fit(placeholder, size, text_box.w);
                    p.text_in(&hint, text_box, size, c.text_muted, Align::Start);
                }
            } else {
                let w = p.measure(&self.value, size).width;
                // Editing natively, the end of a long value stays in view, as
                // a field's does; at rest it is cut with an ellipsis.
                if editing {
                    let shift = (w - text_box.w + 2.0).max(0.0);
                    let shifted = Rect::new(text_box.x - shift, text_box.y, w + 4.0, text_box.h);
                    with_clip(text_box, || {
                        p.text_in(&self.value, shifted, size, c.text_primary, Align::Start);
                    });
                } else {
                    let shown = p.fit(&self.value, size, text_box.w);
                    p.text_in(&shown, text_box, size, c.text_primary, Align::Start);
                }
            }
            if editing {
                let w = p.measure(&self.value, size).width.min(text_box.w - 2.0);
                // The caret blinks once a second, on the host's clock.
                if p.time().fract() < 0.5 {
                    let x = text_box.x + w + 1.0;
                    let h = size * 1.2;
                    draw_rectangle(x, rect.center().y - h * 0.5, 1.5, h, c.accent);
                }
            }
        }
        reply
    }
}
