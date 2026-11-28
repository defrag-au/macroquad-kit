# macroquad-app

The shell for a macroquad app that is not a game: the page frame, how you move
through it, and how you type into it. Run the app on
`macroquad_gamekit::Stage::Fluid` (one stage unit per point) and lay it out each
frame with `shell_layout`. The crate brings what `macroquad-widgets`
deliberately refuses — routes, real text fields with the phone's keyboard, a
long clipped grid and a page that scrolls.

`CATALOG.md` is the module index. `examples/shell.rs` is the reference app: two
thousand cards, a search field, filters, a detail screen behind Back, the app
bar, the navigation and toasts. `examples/form.rs` is the form: three fields, a
validation error, a page of settings and a footer that stays disabled until the
handle is valid. `examples/notes.rs` is the multi-line one: a title and a single
`TextArea` holding a whole note — it wraps, grows to a cap, scrolls inside, and
its caret is kept above the keyboard. Copy their shape.

## The frame

`shell_layout(size, insets, has_navigation)` returns the safe area, the app bar
band and its control row, the navigation (a bottom bar on a phone, a rail on
anything wider), the body and the gutter. The bars reach the screen's edges so
their colour fills the notch; their contents stay inside the safe area. While
the keyboard is open the bottom bar is not laid out and the body runs down to
the keyboard's top.

## Screens

- A **long list** is `List`: fixed-height rows, virtualised, scrolled with a
  thumb, and the host draws each row. `ArtGrid` is the same idea for square art
  in a grid. There is **no layout engine and no row widget**: a row's contents
  and its hit target are the host's, which is what keeps a settings screen and a
  trait list from growing a flexbox. `to_top` resets the scroll when a filter
  changes; a count of zero draws no rows and has no scroll range, so the host
  draws its `Message` in the area.
- A **detail or settings screen** that scrolls as a whole is `Page`: `begin`
  moves it and says where to lay out; `end` records where the layout finished,
  which is the scroll's end next frame. `reveal` scrolls it so a caret's box —
  `TextArea::caret_rect` — stays above a reserved band at the bottom, which is
  the keyboard while it is open. Pass 0 for that band when the page is already
  inside a body `shell_layout` shortened for the keyboard.
- **Empty, loading and failed** states are `macroquad_widgets::Message` — from a
  `Load`/`Fetch`, or from a local filter that matched nothing. `show`/`show_in`
  return whether its action was tapped, so a "Clear search" action is one call
  plus the filter reset. Do not draw your own paragraph of apology.
- **Routing**: name your screens with a `Route`, parse and write the hash, poll
  once a frame, and show what `poll` reports. The app bar's arrow is
  `Router::up(parent)` when back stays inside the app, and `Router::back()` for
  the browser's back and Escape; the example shows both. The router moves
  screens, not their state: field values live on your `Game`, so back and
  forward keep them, but a reload loses anything the route does not carry — put
  what must survive in the hash.

## Data

`Load` and `Fetch` decode a reply into a type you own, so that type derives
`serde::Deserialize`; a client using either carries `serde` with `derive`.
`Load::Failed`'s reason is the transport's, not a sentence — offline it reads
`Connection Failed: Connect error: Connection refused (os error 111)` — so map it
before showing it, and let `Message` show words you chose.

There is no local storage: a draft survives back and forward because it lives on
your `Game`, but a reload loses anything that is not in the route or on a
server.

## Typing

One `Keyboard` per app, wrapped around the frame's fields with
`keyboard.begin(frame)` and `keyboard.end()`. `TextField::show` takes the
painter, the keyboard, its rect, a `FieldKind` (which decides the phone's
keyboard and its Search key) and a placeholder. On the web the canvas cannot
take text, so while a field is edited a real `<input>` sits over it — the page
half is the app-shell page script, stamped as `gamekit-app-shell.js`
(`macroquad_gamekit::web::PageScript::AppShell`).

`TextArea::show` takes the same keyboard and a `TextAreaSpec` — the kind, a
placeholder, a least and a greatest height, and an optional character limit —
with the frame's `ScrollInput` and `dt`. The area grows with its text, up to the
cap, then scrolls inside on its own. `TextArea::height()` is where the next
thing down the page goes, and `TextArea::caret_rect()` is what `Page::reveal`
keeps above the keyboard. Return is a newline and Ctrl/Cmd+Enter is the submit.
Natively it edits with the arrows, Home and End, Delete, shift-selection,
select-all, copy, cut and paste; on the web the page's element is a real
`<textarea>`, so the phone's autocorrect, paste and IME apply, and the page
draws the text while the area is edited. A screen can have both kinds: the page
makes the element the focused field needs and reuses it until the other kind
is focused.

Every `TextField` draws its own × once it has a value, and a `Search` field
adds the lens; a clear is a `FieldReply.changed` like typing is. There is no
error state: draw the invalid stroke and the message under the field yourself,
and pass `enabled = false` to `Painter::button` until it validates.

The page's field draws in the browser's font unless the app names its own.
Call `Keyboard::input_font("Noto Sans", "assets/NotoSans-Bold.ttf")` once: the
page loads a `FontFace` from that URL, so the text does not change weight when a
field takes the focus. `mq-bundle --assets <dir>` stages the file at `assets/`
beside the page, and the URL is relative, so `--base` works too. The page also
clips the input to `Keyboard::clip(rect)` — the body a screen draws its fields
in — so a field scrolled under the app bar is cut exactly as the canvas cuts it,
not left floating over the chrome.

The page's input is at least 16 px, because a phone zooms into a smaller one and
does not zoom back out. `TextField` draws at `TextSize::Md` — 14 on the canvas
ramp — so its text grows slightly when the field takes the focus. A field that
must not move needs 16 pt or more, which the widget does not yet take.

## Drawing

Draw text through the kit's `Painter` and `macroquad-text`, at `frame.px`, and
only when `frame.text` is true (it is false while the window settles). Text
drawn too early can vanish for a frame, before the glyph atlas has warmed; the
preloader covers the settle in these examples, and a client with a slow first
layout should gate its text. `Painter` resolves sizes through the theme ramp, so
a point size is never written down.

`AppLight` is the shell's light, for everything a flat fill cannot draw. Make
one once the window exists and keep it — one for the app, since it holds three
of macroquad's thirty-two pipelines:

- `backdrop(body, clock, &theme)` first, over `shell_layout`'s body: the
  theme's ground with two slow pools of its cyan and magenta, faded out along
  the top and left edges so it meets the app bar and the rail without a seam.
- `shadow(rect, radius, lift)` and `glow(rect, radius, spread, color)` before
  the thing they are under; `sheen(rect, radius, phase, strength)` over art,
  with `AppLight::sweep(clock, period, sweep)` for its phase.
- `POINTER_W` is the narrowest body on which a card should answer the pointer.

On a backend whose shaders do not compile it draws nothing (`lit()` says so)
and the app is the flat one it would have been. A floating panel takes the same
shadow: `macroquad_widgets::note(p, r, &lines, NoteShadow::Cast(&|r, radius|
light.shadow(r, radius, 10.0)))`. The storybook's "app light" stories show all
of it at a phone's width and a desk's.

## Captures

An app uses the gamekit harness flags, not the storybook's:

```sh
cargo run -p my-app -- --shot .tmp/phone.png --size 390x844
cargo run -p my-app -- --route /item/41 --shot .tmp/detail.png --size 390x844
cargo run -p my-app -- --shot .tmp/notch.png --size 390x844 --insets 47,0,34,0
cargo run -p my-app -- --plan .tmp/plan.txt --size 390x844   # several states, one launch
```

- `--size` is the window and the capture; the capture draws into its own target.
- `--insets` is `top,right,bottom,left[,keyboard]`, in points. The keyboard
  value only reserves the band. A capture can still show a field being edited:
  `Keyboard::focus(id)` focuses it as a tap would, so a `set focus handle` line
  in `Game::setup` gives the caret and the keyboard-open layout. The IME is the
  one thing a capture cannot show.
- The `.txt` beside the image is the second check. `--fail-on-problems` exits 2
  when the report finds a problem (text off the surface, cut short, below 8 pt,
  overlapping); `--allow off,cut,small,overlap` excludes a class, so a screen
  that exists to show a cut passes `cut` and still fails on everything else.
  Both flags apply to `--plan` too, to every state it captures, and a plan stops
  at the first section whose capture fails — later sections are not captured.
- The report checks text against the capture's bounds, not against what covers
  it: a row under `with_clip` counts as on-surface, and a row hidden behind the
  keyboard band is not flagged. Read the image for what is occluded.
- A plan file is sections: `[name]`, then `set <line>` lines — each handed to
  `Game::setup` — then `shot <frame> <path>`, and `frames <first>-<last> <path>`
  for a run of frames. Frames count from the section's start at sixty a second.
  There is no wait-for-a-condition: a reply or an animation is captured by
  choosing a later frame.
- A plan cannot tap, drag or type. A section reaches its state through
  `Game::setup` lines — `set search 12` in `examples/shell.rs` — and the app
  decides what each line means, so `set route /prefs` and `set scroll bottom`
  are your own conventions, not the harness's. The same `Game` runs every
  section, so state carries over unless `setup` resets it.
- `window_conf` must be `harness::Args::read().window_conf(conf)`, or a capture
  opens a window (and panics with no display). `examples/shell.rs` is the shape.

The full flag list is the `//!` header of
`gaming/macroquad-gamekit/src/harness.rs`.

## Fonts and web

The kit ships no font for consumers. The examples use Noto Sans Bold and
JetBrains Mono (both OFL) from `ui/macroquad-storybook/assets/`; copy the faces
you want into your crate and load them with `load_font`, so the glyph gate can
warm them.

A third face is optional: a regular cut for captions and prose, handed to the
painter with `Painter::new(..).with_body(Some(&regular))` and drawn with
`p.body`, `p.body_in` and `Line::body()`. `NotoSans-Regular-latin.ttf` in the
same directory is a 29 KB Latin subset of Noto Sans 2.013 (the unhinted build):
the Latin characters, punctuation and common symbols, with the minus sign `−`
U+2212 and `₳` U+20B3 for figures. An app whose page draws its text hands that
face over too, with `dom::register_body_font`, or its body runs come out bold
in the browser. Naming the body face does not switch a page to DOM text by
itself: `dom::register_font` with the proportional face is the opt-in, and a
body or mono face registered before it is held and sent with it.

The page needs the shell's plugin. `build.rs` can stamp it through the gamekit,
which does not compile this crate (or its native HTTP stack) for the host:

```rust
use macroquad_gamekit::web::{PageScript, stamp_scripts};
stamp_scripts(std::path::Path::new("web"), &[PageScript::AppShell])?;
```

`macroquad_app::PLUGIN_JS` is the same text, for a build script that writes the
file itself. The bundle stages that directory with `--web`;
`ui/macroquad-bundle/README.md` has the rest.

Stamping only writes, and the removal of an old name runs only when cargo
re-runs the build script: a kit rev bump does, because the gamekit is a
build-dependency, but a build with nothing changed does not. So a `web/` built
before the page script moved into the gamekit can still hold `app.js`. That is a
build failure now, not a silent double load: `mq-bundle` refuses two scripts that
register the same miniquad plugin, naming both (`✗ app.js and
gamekit-app-shell.js both register …`). Delete the stale file — or, if your
`build.rs` removes it, touch `build.rs` and run `mq-bundle` again so the removal
runs; a bare `cargo build --target wasm32-unknown-unknown` runs the script and
then fails to link without `--allow-undefined`
(`ui/macroquad-bundle/README.md` says why). `ui/macroquad-wallet-link/build.rs`
is the worked example.

## Android

The app lives in a library target for `mq-apk`, with `quad_main` exported from
it, and carries its own `android/AndroidManifest.xml`.
`ui/macroquad-apk/README.md` has the shape, and
`ui/macroquad-apk/android/AndroidManifest.example.xml` is a minimal phone
manifest to copy. An app that uses `http` or `Fetch` needs
`android.permission.INTERNET` in it; the example carries the line.
