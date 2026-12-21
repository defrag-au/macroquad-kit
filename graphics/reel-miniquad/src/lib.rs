//! A `kit-reel` film played live, for judging how it moves before a full
//! render is paid for.
//!
//! The host owns the model and its [`cel_miniquad::Cel`]; a [`Player`] owns
//! the film and where it is in it. Each frame the host asks the player for
//! every bone's move ([`Player::moves`]) and the camera ([`Player::view`]),
//! places and draws, then lets the player draw its timeline over the
//! picture ([`Player::bar`]).
//!
//! ```text
//! space        play or stop          left, right   a second back or on
//! , and .      a frame back or on    home          the start
//! 1 2 3 4      full, half, quarter and tenth speed
//! L            loop the film, or the shot it is in, or stop at the end
//! click or drag on the timeline to go there
//! ```
//!
//! A [`Watch`] reads the script again when its file changes, so an edit
//! shows within a moment. A script with a mistake keeps the last good film
//! playing and shows the mistake with its line ([`Player::replace`]).

use cel_miniquad::{Stand, View};
use kit_parts::parts::Affine;
use kit_reel::{Film, Reel};
use kit_rig::ScriptError;
use macroquad::prelude::*;

/// Whether the film is running.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Run {
    Playing,
    Stopped,
}

/// How fast it plays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Speed {
    Full,
    Half,
    Quarter,
    Tenth,
}

impl Speed {
    /// Seconds of film to a second of looking.
    pub fn rate(self) -> f32 {
        match self {
            Speed::Full => 1.0,
            Speed::Half => 0.5,
            Speed::Quarter => 0.25,
            Speed::Tenth => 0.1,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Speed::Full => "full speed",
            Speed::Half => "half speed",
            Speed::Quarter => "quarter speed",
            Speed::Tenth => "tenth speed",
        }
    }
}

/// What happens at the end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Round {
    /// The whole film again.
    Film,
    /// The shot it is in again.
    Shot,
    /// It stops on its last frame.
    Once,
}

impl Round {
    fn name(self) -> &'static str {
        match self {
            Round::Film => "looping the film",
            Round::Shot => "looping this shot",
            Round::Once => "once through",
        }
    }
}

/// How the timeline is drawn. Pixels of the screen, and colours.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bar {
    pub height: f32,
    pub margin: f32,
    pub text: f32,
    pub back: Color,
    pub walk: Color,
    pub key: Color,
    pub cut: Color,
    pub head: Color,
    pub fault: Color,
}

impl Bar {
    pub const PLAIN: Bar = Bar {
        height: 28.0,
        margin: 12.0,
        text: 18.0,
        back: Color::new(0.0, 0.0, 0.0, 0.55),
        walk: Color::new(0.45, 0.75, 0.55, 0.45),
        key: Color::new(1.0, 1.0, 1.0, 0.55),
        cut: Color::new(1.0, 0.8, 0.3, 0.9),
        head: Color::new(1.0, 1.0, 1.0, 1.0),
        fault: Color::new(1.0, 0.45, 0.4, 1.0),
    };
}

/// A film and where it is in it.
pub struct Player {
    pub reel: Reel,
    film: Film,
    /// Seconds into the film.
    pub at: f32,
    pub run: Run,
    pub speed: Speed,
    pub round: Round,
    /// What was wrong with the script when it was last read again.
    pub fault: Option<ScriptError>,
    /// Whether the timeline has hold of the pointer.
    scrubbing: bool,
}

impl Player {
    pub fn new(reel: Reel, film: Film) -> Self {
        Self {
            reel,
            film,
            at: 0.0,
            run: Run::Playing,
            speed: Speed::Full,
            round: Round::Film,
            fault: None,
            scrubbing: false,
        }
    }

    /// Take a script read again: a good one plays from where the last was;
    /// one with a mistake leaves the last playing and shows the mistake.
    pub fn replace(&mut self, loaded: Result<(Reel, Film), ScriptError>) {
        match loaded {
            Ok((reel, film)) => {
                self.reel = reel;
                self.film = film;
                self.at = self.at.min(self.last());
                self.fault = None;
            }
            Err(fault) => self.fault = Some(fault),
        }
    }

    /// The last instant there is a frame for.
    fn last(&self) -> f32 {
        self.reel.count().saturating_sub(1) as f32 / self.reel.fps as f32
    }

    /// The shot it is in, and when that starts and ends.
    fn shot(&self) -> (usize, [f32; 2]) {
        let k = self.reel.shot_at(self.at);
        let start = self.reel.shots.get(k).map_or(0.0, |shot| shot.start);
        let end = self
            .reel
            .shots
            .get(k + 1)
            .map_or(self.reel.length, |next| next.start);
        (k, [start, end])
    }

    /// Go to `at`, kept inside the film.
    pub fn seek(&mut self, at: f32) {
        self.at = at.clamp(0.0, self.last());
    }

    /// Let `seconds` of looking pass.
    pub fn advance(&mut self, seconds: f32) {
        if self.run == Run::Stopped {
            return;
        }
        let (_, [start, end]) = self.shot();
        let to = self.at + seconds * self.speed.rate();
        let frame = 1.0 / self.reel.fps as f32;
        match self.round {
            Round::Shot if to >= end - frame => self.at = start,
            Round::Film if to > self.last() => self.at = 0.0,
            Round::Once if to >= self.last() => {
                self.at = self.last();
                self.run = Run::Stopped;
            }
            _ => self.at = to,
        }
    }

    /// Read the keyboard.
    pub fn keys(&mut self) {
        let frame = 1.0 / self.reel.fps as f32;
        if is_key_pressed(KeyCode::Space) {
            self.run = match self.run {
                Run::Playing => Run::Stopped,
                // Stopped at the end: from the start again.
                Run::Stopped if self.at >= self.last() => {
                    self.at = 0.0;
                    Run::Playing
                }
                Run::Stopped => Run::Playing,
            };
        }
        for (key, by) in [
            (KeyCode::Left, -1.0),
            (KeyCode::Right, 1.0),
            (KeyCode::Comma, -frame),
            (KeyCode::Period, frame),
        ] {
            if is_key_pressed(key) {
                // A step lands on a frame, so `,` and `.` show what a
                // render will.
                let to = ((self.at + by) / frame).round() * frame;
                self.seek(to);
                if by.abs() <= frame {
                    self.run = Run::Stopped;
                }
            }
        }
        if is_key_pressed(KeyCode::Home) {
            self.seek(0.0);
        }
        for (key, speed) in [
            (KeyCode::Key1, Speed::Full),
            (KeyCode::Key2, Speed::Half),
            (KeyCode::Key3, Speed::Quarter),
            (KeyCode::Key4, Speed::Tenth),
        ] {
            if is_key_pressed(key) {
                self.speed = speed;
            }
        }
        if is_key_pressed(KeyCode::L) {
            self.round = match self.round {
                Round::Film => Round::Shot,
                Round::Shot => Round::Once,
                Round::Once => Round::Film,
            };
        }
    }

    /// Every bone's move now, in the rig's order.
    pub fn moves(&self) -> Vec<Affine> {
        self.reel.rig.skeleton.moves(&self.film.at(self.at))
    }

    /// The camera now, as the renderer takes one. A film's lens is long, so
    /// drawn square-on it frames what the lens does at its subject.
    pub fn view(&self) -> View {
        let camera = self.reel.camera_at(&self.film, self.at);
        View {
            toward: camera.toward,
            target: camera.target,
            half_height: camera.frame,
            canvas: self.reel.canvas,
            // A film's camera stands inside its set: what is behind it,
            // a backdrop's near side, is not in the picture.
            stand: Stand::At(camera.distance),
        }
    }

    /// Where the film is, in words.
    pub fn caption(&self) -> String {
        let (shot, _) = self.shot();
        let frame = (self.at * self.reel.fps as f32).round() as u32;
        let run = match self.run {
            Run::Playing => self.speed.name(),
            Run::Stopped => "stopped",
        };
        format!(
            "{:5.2} s   frame {frame} of {}   shot {} of {}   {run}   {}",
            self.at,
            self.reel.count(),
            shot + 1,
            self.reel.shots.len(),
            self.round.name()
        )
    }

    /// Draw the timeline along the bottom of the screen, and go where it is
    /// pressed: the walks, each key, each cut, and where the film is. A
    /// mistake in the script as last read is shown above it.
    pub fn bar(&mut self, look: &Bar) {
        let (wide, tall) = (screen_width(), screen_height());
        let left = look.margin;
        let across = (wide - 2.0 * look.margin).max(1.0);
        let top = tall - look.margin - look.height;
        let x = |t: f32| left + across * (t / self.reel.length).clamp(0.0, 1.0);

        draw_rectangle(left, top, across, look.height, look.back);
        for walk in &self.reel.walks {
            let [from, to] = walk.span;
            draw_rectangle(x(from), top, x(to) - x(from), look.height, look.walk);
        }
        for key in &self.reel.keys {
            let at = x(key.at);
            draw_line(
                at,
                top + look.height * 0.6,
                at,
                top + look.height,
                1.0,
                look.key,
            );
        }
        for shot in &self.reel.shots {
            let at = x(shot.start);
            draw_line(at, top, at, top + look.height, 2.0, look.cut);
        }
        let head = x(self.at);
        draw_line(
            head,
            top - 4.0,
            head,
            top + look.height + 4.0,
            2.0,
            look.head,
        );

        let mut line = top - look.margin * 0.5;
        draw_text(self.caption(), left, line, look.text, look.head);
        if let Some(fault) = &self.fault {
            line -= look.text * 1.2;
            draw_text(
                format!("the script was not taken: {fault}"),
                left,
                line,
                look.text,
                look.fault,
            );
        }

        let (px, py) = mouse_position();
        let over = py >= top - 4.0 && py <= top + look.height + 4.0 && px >= left - 4.0;
        if is_mouse_button_pressed(MouseButton::Left) && over {
            self.scrubbing = true;
        }
        if !is_mouse_button_down(MouseButton::Left) {
            self.scrubbing = false;
        }
        if self.scrubbing {
            self.seek((px - left) / across * self.reel.length);
        }
    }

    /// Whether the timeline has hold of the pointer, so a host that pans
    /// with it leaves it alone.
    pub fn scrubbing(&self) -> bool {
        self.scrubbing
    }
}

/// A script's file, read again when it changes. On the web there is no file
/// to watch, and it never changes.
pub struct Watch {
    #[cfg(not(target_arch = "wasm32"))]
    path: std::path::PathBuf,
    #[cfg(not(target_arch = "wasm32"))]
    seen: Option<std::time::SystemTime>,
}

impl Watch {
    /// Watch `path`, taking it as it stands now for read.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn new(path: impl Into<std::path::PathBuf>) -> Self {
        let path = path.into();
        let seen = Self::written(&path);
        Self { path, seen }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn written(path: &std::path::Path) -> Option<std::time::SystemTime> {
        std::fs::metadata(path).and_then(|m| m.modified()).ok()
    }

    /// The script, if its file has been written since it was last read. A
    /// file that cannot be read (an editor half way through saving it) is
    /// tried again next time.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn changed(&mut self) -> Option<String> {
        let written = Self::written(&self.path);
        if written == self.seen {
            return None;
        }
        let source = std::fs::read_to_string(&self.path).ok()?;
        self.seen = written;
        Some(source)
    }

    /// On the web there is nothing at `path` to watch.
    #[cfg(target_arch = "wasm32")]
    pub fn new(_path: impl Into<std::path::PathBuf>) -> Self {
        Self {}
    }

    #[cfg(target_arch = "wasm32")]
    pub fn changed(&mut self) -> Option<String> {
        None
    }
}
