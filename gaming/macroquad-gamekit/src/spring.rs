//! `Spring` — a value that moves towards a target and keeps its speed when the
//! target changes: the one to hold for anything a player can interrupt.
//!
//! [`Animated`](crate::Animated) eases over a fixed time, and a new target
//! starts a new ease: the value carries on from where it is, but its speed
//! starts again, which shows as a hitch. A spring carries both. Hold `Animated`
//! for a move that plays through and must end on time, and `Spring` for one
//! whose target may change on the way: a selection, a drag let go, a panel
//! opened and shut again.
//!
//! The motion is solved exactly rather than stepped, so it is the same at any
//! frame rate and a long frame cannot make it blow up.
//!
//! ```ignore
//! let mut x = Spring::new(0.0, Feel::SMOOTH);
//! x.to(100.0);
//! x.update(dt);
//! draw_at(x.get());
//! ```

use std::f32::consts::TAU;

use macroquad::prelude::{Color, Rect, Vec2};

/// How a spring moves: how long it takes and how much it bounces.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Feel {
    /// Roughly how long a move takes to look finished, in seconds. The last
    /// sliver takes longer: ask [`Spring::settled`], not a clock.
    pub duration: f32,
    /// 0 arrives without passing the target; towards 1 it swings past and
    /// back for longer. Held to 0..=[`Feel::MAX_BOUNCE`].
    pub bounce: f32,
}

impl Feel {
    /// No bounce: panels, selections, anything carrying information.
    pub const SMOOTH: Self = Self::new(0.4, 0.0);
    /// One visible overshoot: a card landing, a token picked up.
    pub const BOUNCY: Self = Self::new(0.4, 0.3);

    /// A spring with no damping at all would never come to rest.
    pub const MAX_BOUNCE: f32 = 0.95;

    pub const fn new(duration: f32, bounce: f32) -> Self {
        Self { duration, bounce }
    }

    /// Radians a second the spring would swing at with no damping.
    fn frequency(self) -> f32 {
        TAU / self.duration
    }

    /// 1 is critically damped: the fastest arrival with no overshoot.
    fn damping(self) -> f32 {
        1.0 - self.bounce.clamp(0.0, Self::MAX_BOUNCE)
    }
}

/// A value a [`Spring`] can move: up to four numbers, each sprung on its own.
pub trait Springy: Copy {
    fn split(self) -> [f32; 4];
    fn join(parts: [f32; 4]) -> Self;
}

impl Springy for f32 {
    fn split(self) -> [f32; 4] {
        [self, 0.0, 0.0, 0.0]
    }

    fn join([x, ..]: [f32; 4]) -> Self {
        x
    }
}

impl Springy for Vec2 {
    fn split(self) -> [f32; 4] {
        [self.x, self.y, 0.0, 0.0]
    }

    fn join([x, y, ..]: [f32; 4]) -> Self {
        Vec2::new(x, y)
    }
}

/// Position and size together. A bouncing size can pass through zero, so a
/// size is held at zero or more.
impl Springy for Rect {
    fn split(self) -> [f32; 4] {
        [self.x, self.y, self.w, self.h]
    }

    fn join([x, y, w, h]: [f32; 4]) -> Self {
        Rect::new(x, y, w.max(0.0), h.max(0.0))
    }
}

/// Channels are held to 0..=1, which a bounce would otherwise leave.
impl Springy for Color {
    fn split(self) -> [f32; 4] {
        [self.r, self.g, self.b, self.a]
    }

    fn join(parts: [f32; 4]) -> Self {
        let [r, g, b, a] = parts.map(|c| c.clamp(0.0, 1.0));
        Color::new(r, g, b, a)
    }
}

/// One number's motion, measured from the target.
#[derive(Clone, Copy, Debug, Default)]
struct Offset {
    distance: f32,
    speed: f32,
}

impl Offset {
    /// The damped spring's exact solution, `dt` seconds on.
    fn after(self, dt: f32, feel: Feel) -> Self {
        let Self { distance, speed } = self;
        let frequency = feel.frequency();
        let damping = feel.damping();
        let decay = (-damping * frequency * dt).exp();
        if damping >= 1.0 {
            let drift = speed + frequency * distance;
            return Self {
                distance: decay * (distance + drift * dt),
                speed: decay * (speed - frequency * drift * dt),
            };
        }
        let swing = frequency * (1.0 - damping * damping).sqrt();
        let (sin, cos) = (swing * dt).sin_cos();
        let pull = damping * frequency;
        Self {
            distance: decay * (distance * cos + (speed + pull * distance) / swing * sin),
            speed: decay
                * (speed * cos - (pull * speed + frequency * frequency * distance) / swing * sin),
        }
    }

    /// How far this could still carry the value, in the value's own units.
    fn reach(self, feel: Feel) -> f32 {
        self.distance.abs().max(self.speed.abs() / feel.frequency())
    }
}

/// The part of a move small enough to call finished: a tenth of a point in a
/// thousand.
const REST: f32 = 1e-4;

#[derive(Clone, Copy, Debug)]
pub struct Spring<T> {
    feel: Feel,
    target: T,
    offsets: [Offset; 4],
    /// The reach of the current move when it began; 0 at rest.
    span: f32,
}

impl<T: Springy> Spring<T> {
    pub fn new(value: T, feel: Feel) -> Self {
        Self {
            feel,
            target: value,
            offsets: [Offset::default(); 4],
            span: 0.0,
        }
    }

    /// The value this frame.
    pub fn get(&self) -> T {
        if self.settled() {
            return self.target;
        }
        T::join(self.position())
    }

    /// Where it is heading, or where it is if still.
    pub fn target(&self) -> T {
        self.target
    }

    /// Jump, cancelling any movement.
    pub fn set(&mut self, value: T) {
        *self = Self::new(value, self.feel);
    }

    /// Move to `target` from here, at the speed it is already going. Calling
    /// this every frame with the same target is harmless.
    pub fn to(&mut self, target: T) {
        let to = target.split();
        if to == self.target.split() {
            return;
        }
        let from = self.position();
        for (offset, (from, to)) in self.offsets.iter_mut().zip(from.into_iter().zip(to)) {
            offset.distance = from - to;
        }
        self.target = target;
        self.span = self.reach();
    }

    pub fn update(&mut self, dt: f32) {
        if self.settled() {
            return;
        }
        if self.feel.duration <= 0.0 {
            self.set(self.target);
            return;
        }
        let dt = dt.max(0.0);
        self.offsets = self.offsets.map(|o| o.after(dt, self.feel));
        if self.reach() <= self.span * REST {
            self.set(self.target);
        }
    }

    pub fn settled(&self) -> bool {
        self.span == 0.0
    }

    /// Unclamped, so a bounce past a colour's range is not lost on the way.
    fn position(&self) -> [f32; 4] {
        let mut at = self.target.split();
        for (at, offset) in at.iter_mut().zip(self.offsets) {
            *at += offset.distance;
        }
        at
    }

    fn reach(&self) -> f32 {
        self.offsets
            .iter()
            .map(|o| o.reach(self.feel))
            .fold(0.0, f32::max)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: f32 = 1.0 / 64.0;

    /// Speed across a short step, as an eye would judge it.
    fn speed(s: &Spring<f32>) -> f32 {
        let dt = 1.0 / 4096.0;
        let mut next = *s;
        next.update(dt);
        (next.get() - s.get()) / dt
    }

    fn run(s: &mut Spring<f32>, seconds: f32) {
        for _ in 0..(seconds / FRAME) as usize {
            s.update(FRAME);
        }
    }

    #[test]
    fn it_arrives_exactly_and_settles() {
        for feel in [Feel::SMOOTH, Feel::BOUNCY] {
            let mut s = Spring::new(0.0, feel);
            assert!(s.settled());
            s.to(100.0);
            assert!(!s.settled());
            run(&mut s, 3.0);
            assert!(s.settled(), "{feel:?}");
            assert_eq!(s.get(), 100.0, "{feel:?}");
        }
    }

    #[test]
    fn even_the_loosest_spring_comes_to_rest() {
        let mut s = Spring::new(0.0, Feel::new(0.4, 5.0));
        s.to(1.0);
        run(&mut s, 20.0);
        assert!(s.settled());
    }

    #[test]
    fn a_new_target_keeps_the_place_and_the_speed() {
        for feel in [Feel::SMOOTH, Feel::BOUNCY] {
            for target in [300.0, -50.0] {
                let mut s = Spring::new(0.0, feel);
                s.to(100.0);
                run(&mut s, 0.125);
                let (place, before) = (s.get(), speed(&s));
                assert!(before > 100.0, "still moving: {before}");
                s.to(target);
                let after = speed(&s);
                assert!((s.get() - place).abs() < 1e-3);
                assert!(
                    (after - before).abs() < before * 0.05,
                    "{feel:?} to {target}: {before} then {after}"
                );
            }
        }
    }

    #[test]
    fn it_only_overshoots_when_asked_to_bounce() {
        let peak = |feel| {
            let mut s = Spring::new(0.0, feel);
            s.to(1.0);
            (0..256).fold(0.0_f32, |peak, _| {
                s.update(FRAME);
                peak.max(s.get())
            })
        };
        assert!(peak(Feel::SMOOTH) <= 1.0);
        assert!(peak(Feel::BOUNCY) > 1.02);
    }

    #[test]
    fn the_frame_rate_does_not_change_the_motion() {
        for feel in [Feel::SMOOTH, Feel::BOUNCY] {
            let mut fine = Spring::new(0.0, feel);
            let mut coarse = fine;
            fine.to(100.0);
            coarse.to(100.0);
            for _ in 0..16 {
                fine.update(FRAME);
            }
            coarse.update(FRAME * 16.0);
            assert!((fine.get() - coarse.get()).abs() < 0.01, "{feel:?}");
        }
    }

    #[test]
    fn asking_again_for_the_same_target_changes_nothing() {
        let mut asked = Spring::new(0.0, Feel::BOUNCY);
        asked.to(1.0);
        let mut left = asked;
        for _ in 0..192 {
            asked.to(1.0);
            asked.update(FRAME);
            left.update(FRAME);
            assert_eq!(asked.get(), left.get());
        }
        assert!(asked.settled());
    }

    #[test]
    fn no_duration_is_a_jump() {
        let mut s = Spring::new(0.0, Feel::new(0.0, 0.0));
        s.to(1.0);
        s.update(FRAME);
        assert_eq!(s.get(), 1.0);
        assert!(s.settled());
    }

    #[test]
    fn a_bouncing_colour_and_size_stay_in_range() {
        let mut ink = Spring::new(Color::new(0.0, 0.0, 0.0, 0.0), Feel::BOUNCY);
        let mut tile = Spring::new(Rect::new(0.0, 0.0, 80.0, 80.0), Feel::BOUNCY);
        ink.to(Color::new(1.0, 1.0, 1.0, 1.0));
        tile.to(Rect::new(40.0, 0.0, 0.0, 0.0));
        for _ in 0..192 {
            ink.update(FRAME);
            tile.update(FRAME);
            assert!(ink.get().r <= 1.0 && ink.get().a <= 1.0);
            assert!(tile.get().w >= 0.0);
        }
    }
}
