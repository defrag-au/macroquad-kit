//! `Router` — the app's route kept in the page's hash, so a reload, a shared
//! link and the phone's back gesture all land where the reader expects.
//!
//! The app names its screens with a [`Route`] (its own enum, parsed from and
//! written to the hash) and moves with [`Router::push`] and
//! [`Router::replace`]. Once a frame, [`Router::poll`] reports a move the
//! browser made by itself (back, forward, a typed address), and the app shows
//! that route.
//!
//! The router also keeps the stack of routes visited this session, so an app
//! bar's back arrow can ask [`Router::up`] to go back when going back stays
//! inside the app, and to replace the route with the parent when the reader
//! arrived by a link and back would leave.
//!
//! Natively there is no page: the history is the same stack, in memory,
//! `--route <hash>` opens a deep screen for a capture, and [`Router::back`]
//! moves within the stack and is reported by the next [`Router::poll`].

/// A screen of the app, as the page's hash spells it (without the `#`).
pub trait Route: Clone + PartialEq {
    /// The route a hash names. Every hash names one: an unknown hash is the
    /// app's home, or its own "not found".
    fn parse(hash: &str) -> Self;
    /// The hash that names this route.
    fn to_hash(&self) -> String;
}

#[cfg(target_arch = "wasm32")]
mod page {
    use sapp_jsutils::JsObject;

    #[link(wasm_import_module = "env")]
    unsafe extern "C" {
        fn app_hash() -> JsObject;
        fn app_history_push(hash: JsObject);
        fn app_history_replace(hash: JsObject);
        fn app_history_back();
        fn app_history_pops() -> u32;
    }

    pub fn hash() -> String {
        let mut s = String::new();
        unsafe { app_hash() }.to_string(&mut s);
        s
    }

    pub fn push(hash: &str) {
        unsafe { app_history_push(JsObject::string(hash)) }
    }

    pub fn replace(hash: &str) {
        unsafe { app_history_replace(JsObject::string(hash)) }
    }

    pub fn back() {
        unsafe { app_history_back() }
    }

    pub fn pops() -> u32 {
        unsafe { app_history_pops() }
    }
}

/// See the [module docs](self).
///
/// # Context
///
/// A route names a screen, but not everything the reader was looking at on
/// it: whose holdings, which filter, which item a list was opened from. `C`
/// is the app's own snapshot of that. [`Router::push_from`] files the
/// snapshot of the screen being left against its place in the history, and
/// when a back (or forward) move lands there again, [`Router::take_restored`]
/// hands it back for the app to put back, so back returns to the screen as
/// it was, not only to its route. An app with nothing to restore leaves `C`
/// as `()` and never calls either.
#[derive(Debug)]
pub struct Router<R: Route, C = ()> {
    current: R,
    /// Hashes visited this session, oldest first, and where in them the
    /// reader is: a back move steps down it, a forward move up.
    stack: Vec<String>,
    /// The context filed against each place in `stack`, when one was.
    saved: Vec<Option<C>>,
    /// The context of the place a move just landed on, until taken.
    restored: Option<C>,
    at: usize,
    /// The browser's move count when last polled.
    #[cfg(target_arch = "wasm32")]
    seen_pops: u32,
    /// A native back move, reported by the next poll as the browser's is.
    #[cfg(not(target_arch = "wasm32"))]
    moved: bool,
}

impl<R: Route, C: Clone> Router<R, C> {
    /// The route the page was opened at (natively, `--route`, else the empty
    /// hash).
    pub fn new() -> Self {
        #[cfg(target_arch = "wasm32")]
        let hash = page::hash();
        #[cfg(not(target_arch = "wasm32"))]
        let hash = crate::flag("--route").unwrap_or_default();
        Self::at(&hash)
    }

    /// A router opened at `hash`, with nothing behind it.
    pub fn at(hash: &str) -> Self {
        let current = R::parse(hash);
        Self {
            stack: vec![current.to_hash()],
            saved: vec![None],
            restored: None,
            current,
            at: 0,
            #[cfg(target_arch = "wasm32")]
            seen_pops: page::pops(),
            #[cfg(not(target_arch = "wasm32"))]
            moved: false,
        }
    }

    /// The route on screen.
    pub fn current(&self) -> &R {
        &self.current
    }

    /// Whether a back move stays inside the app: the reader got here from
    /// another of its screens this session.
    pub fn can_go_back(&self) -> bool {
        self.at > 0
    }

    /// Go to `route`, behind which the current one waits for the back button.
    /// Going where the reader already is does nothing.
    ///
    /// Nothing is filed against the place being left, and anything filed
    /// there by an earlier [`Router::push_from`] is dropped: the reader may
    /// change what it shows from the next screen (a filter sheet clearing a
    /// filter), and coming back must keep that, not put back an older state.
    pub fn push(&mut self, route: R) {
        if route == self.current {
            return;
        }
        self.saved[self.at] = None;
        self.push_keeping(route);
    }

    /// [`Router::push`] without touching what is filed at the place left.
    fn push_keeping(&mut self, route: R) {
        let hash = route.to_hash();
        self.stack.truncate(self.at + 1);
        self.saved.truncate(self.at + 1);
        self.stack.push(hash.clone());
        self.saved.push(None);
        self.at = self.stack.len() - 1;
        self.current = route;
        #[cfg(target_arch = "wasm32")]
        page::push(&hash);
    }

    /// [`Router::push`], filing `here` (the context of the screen being
    /// left) against its place, so a back move to it restores it: see
    /// [`Router::take_restored`].
    pub fn push_from(&mut self, route: R, here: C) {
        if route == self.current {
            return;
        }
        self.saved[self.at] = Some(here);
        self.push_keeping(route);
    }

    /// The context filed against the place the last reported move (see
    /// [`Router::poll`]) landed on, once: put it back. `None` when none was
    /// filed there.
    pub fn take_restored(&mut self) -> Option<C> {
        self.restored.take()
    }

    /// Show `route` in place of the current one, with no new step in the
    /// history: a filter changed, a sheet's detail swapped.
    pub fn replace(&mut self, route: R) {
        if route == self.current {
            return;
        }
        let hash = route.to_hash();
        self.stack[self.at] = hash.clone();
        self.current = route;
        #[cfg(target_arch = "wasm32")]
        page::replace(&hash);
    }

    /// The browser's back button, from inside the app. The move is reported
    /// by the next [`Router::poll`], as one the browser made itself is.
    pub fn back(&mut self) {
        #[cfg(target_arch = "wasm32")]
        page::back();
        #[cfg(not(target_arch = "wasm32"))]
        if self.at > 0 {
            self.at -= 1;
            self.moved = true;
        }
    }

    /// An app bar's back arrow: back, when that stays inside the app;
    /// otherwise `parent` in place of where the reader is, so the arrow never
    /// leaves the app for whatever page linked here.
    pub fn up(&mut self, parent: R) {
        if self.can_go_back() {
            self.back();
        } else {
            self.replace(parent);
        }
    }

    /// Call once a frame, before laying out. `Some` with the new route when
    /// the browser moved (back, forward, a typed address) since the last call.
    pub fn poll(&mut self) -> Option<&R> {
        #[cfg(target_arch = "wasm32")]
        {
            let pops = page::pops();
            if pops == self.seen_pops {
                return None;
            }
            self.seen_pops = pops;
            let hash = page::hash();
            self.arrived(&hash);
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            if !std::mem::take(&mut self.moved) {
                return None;
            }
            self.current = R::parse(&self.stack[self.at]);
            self.restored = self.saved[self.at].clone();
        }
        Some(&self.current)
    }

    /// The browser now shows `hash`: a step back or forward in the stack when
    /// it matches one, else a new place (a typed address) after this one.
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    fn arrived(&mut self, hash: &str) {
        if self.at > 0 && self.stack[self.at - 1] == hash {
            self.at -= 1;
            self.restored = self.saved[self.at].clone();
        } else if self.stack.get(self.at + 1).is_some_and(|h| h == hash) {
            self.at += 1;
            self.restored = self.saved[self.at].clone();
        } else if self.stack[self.at] != hash {
            self.stack.truncate(self.at + 1);
            self.saved.truncate(self.at + 1);
            self.stack.push(hash.to_string());
            self.saved.push(None);
            self.at = self.stack.len() - 1;
        }
        self.current = R::parse(hash);
    }
}

impl<R: Route, C: Clone> Default for Router<R, C> {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone, Debug, PartialEq)]
    enum Screen {
        Home,
        Item(u32),
    }

    impl Route for Screen {
        fn parse(hash: &str) -> Self {
            match hash.strip_prefix("/item/").and_then(|n| n.parse().ok()) {
                Some(n) => Screen::Item(n),
                None => Screen::Home,
            }
        }

        fn to_hash(&self) -> String {
            match self {
                Screen::Home => "/".to_string(),
                Screen::Item(n) => format!("/item/{n}"),
            }
        }
    }

    #[test]
    fn an_unknown_hash_is_home() {
        let r: Router<Screen> = Router::at("nonsense");
        assert_eq!(r.current(), &Screen::Home);
        assert!(!r.can_go_back());
    }

    #[test]
    fn back_returns_to_where_the_reader_came_from() {
        let mut r: Router<Screen> = Router::at("/");
        r.push(Screen::Item(3));
        r.push(Screen::Item(4));
        assert!(r.can_go_back());
        r.back();
        assert_eq!(r.poll(), Some(&Screen::Item(3)));
        assert_eq!(r.poll(), None, "reported once");
        r.back();
        assert_eq!(r.poll(), Some(&Screen::Home));
        assert!(!r.can_go_back());
    }

    #[test]
    fn up_never_leaves_the_app() {
        // Opened from a shared link straight onto an item.
        let mut r: Router<Screen> = Router::at("/item/9");
        r.up(Screen::Home);
        assert_eq!(r.current(), &Screen::Home, "replaced, not gone back");
        assert!(!r.can_go_back());
        // Arrived from home this time: up goes back.
        r.push(Screen::Item(9));
        r.up(Screen::Home);
        assert_eq!(r.poll(), Some(&Screen::Home));
    }

    #[test]
    fn replace_takes_no_step() {
        let mut r: Router<Screen> = Router::at("/");
        r.push(Screen::Item(1));
        r.replace(Screen::Item(2));
        r.back();
        assert_eq!(r.poll(), Some(&Screen::Home));
    }

    #[test]
    fn pushing_where_the_reader_is_does_nothing() {
        let mut r: Router<Screen> = Router::at("/item/1");
        r.push(Screen::Item(1));
        assert!(!r.can_go_back());
    }

    #[test]
    fn back_restores_the_context_the_screen_was_left_in() {
        // The context: which filter the list was showing.
        let mut r: Router<Screen, &str> = Router::at("/");
        r.push_from(Screen::Item(1), "filtered: red");
        r.push_from(Screen::Item(2), "item 1, scrolled");
        r.back();
        assert_eq!(r.poll(), Some(&Screen::Item(1)));
        assert_eq!(r.take_restored(), Some("item 1, scrolled"));
        assert_eq!(r.take_restored(), None, "handed back once");
        r.back();
        assert_eq!(r.poll(), Some(&Screen::Home));
        assert_eq!(r.take_restored(), Some("filtered: red"));
        // The browser's forward move restores what was filed there too.
        r.arrived("/item/1");
        assert_eq!(r.take_restored(), Some("item 1, scrolled"));
        // A fresh push drops what was filed past it.
        r.push_from(Screen::Item(5), "item 1, again");
        r.arrived("/item/1");
        assert_eq!(r.take_restored(), Some("item 1, again"));
        r.arrived("/item/5");
        assert_eq!(r.take_restored(), None, "nothing was filed for it");
    }

    #[test]
    fn a_plain_push_drops_what_was_filed_where_it_leaves() {
        // The list was left for an item once, filtered; back put that back.
        let mut r: Router<Screen, &str> = Router::at("/");
        r.push_from(Screen::Item(1), "filtered: red");
        r.back();
        r.poll();
        assert_eq!(r.take_restored(), Some("filtered: red"));
        // Now a sheet opens on the list and clears the filter, then closes:
        // the old filter must not come back.
        r.push(Screen::Item(9));
        r.back();
        assert_eq!(r.poll(), Some(&Screen::Home));
        assert_eq!(r.take_restored(), None);
    }

    #[test]
    fn the_browsers_own_moves_walk_the_stack() {
        let mut r: Router<Screen> = Router::at("/");
        r.push(Screen::Item(1));
        r.push(Screen::Item(2));
        r.arrived("/item/1");
        assert_eq!(r.current(), &Screen::Item(1));
        assert!(r.can_go_back());
        r.arrived("/item/2");
        assert_eq!(r.current(), &Screen::Item(2), "forward");
        // A typed address is a new place after this one.
        r.arrived("/item/7");
        assert_eq!(r.current(), &Screen::Item(7));
        r.arrived("/item/2");
        assert_eq!(r.current(), &Screen::Item(2), "and back from it");
    }
}
