//! `WalletDock` — every chain's connected wallet in one pill for an app's bar, and the menu it opens: who is connected on each chain, and the way to connect, copy or change each.
//!
//! [`crate::wallet_modal::wallet_button`] is one call to action for a screen
//! that wants *a* wallet. An app that works across chains has several at once
//! — a Cardano wallet and an EVM one, each its own connection — and the reader
//! needs to see which account each is on before they sign with it. So:
//!
//! - **The pill** ([`WalletDock`]) has a disc per chain, always in the same
//!   order, lit in the chain's tint when a wallet is connected on it and
//!   hollow when none is. The dot on a disc says how the connection stands:
//!   green and connected, amber and asking for the reader, a turning ring
//!   while a wallet is being asked. [`DockForm::Named`] writes each connected
//!   account's name beside its disc; [`DockForm::Marks`] is the discs alone,
//!   for a phone's bar.
//! - **The menu** ([`WalletDockMenu`]) drops from the pill: a row per chain
//!   with the wallet's own icon, the account's name, and its address under it.
//!
//! Both read the [`WalletModalVm`] a `WalletConnector` already keeps, so a
//! dock cannot say something its modal does not. The menu reports a
//! [`DockAction`] and connects nothing itself: connecting and the whole
//! account are the modal's ([`crate::wallet_modal::WalletModal`]).
//!
//! Accounts are named by the host when it knows a better name than the chain
//! does (the reader's own name for a wallet): see [`DockName`].

use macroquad::prelude::*;
// The exact discs and arcs: explicit imports shadow the prelude's.
use macroquad_widgets::shape::{draw_arc, draw_circle, draw_circle_lines};
use macroquad_widgets::{
    COPIED_SECS, Painter, Pill, PopoverAction, PopoverSide, PopoverVm, TextSize, check_badge,
    copy_glyph, popover,
};

use crate::ease::Ease;
use crate::shape::{fill_rounded, stroke_rounded};
use crate::tween::{Animated, Lerp};
use crate::wallet_modal::{
    Account, ChainFamily, ChainOption, ChainPhase, Support, WalletModalVm, alpha, chain_mark,
    chain_tint, chevron, fit_address, wallet_icon, wrap,
};

/// The pill's height inside the taller rect it takes taps in, matching an app
/// bar's chips.
const PILL_H: f32 = 32.0;
/// A chain's disc.
const DISC: f32 = 22.0;
/// Between discs that carry no name.
const DISC_GAP: f32 = 5.0;
/// Inside the pill, before the first disc and after the last thing.
const PAD: f32 = 6.0;
/// Between a disc and the name beside it.
const NAME_GAP: f32 = 6.0;
/// After a name, before the next chain's disc.
const NAME_AFTER: f32 = 10.0;
/// The most a name takes: a long handle is cut, the menu has it whole.
const NAME_MAX: f32 = 120.0;
/// What the pill says with nothing connected, when it has the room.
const INVITE: &str = "Connect";

/// The menu's content, in points.
const MENU_W: f32 = 312.0;
const ROW_H: f32 = 60.0;
const ROW_GAP: f32 = 8.0;
const ICON: f32 = 36.0;
/// A fault's message, under its row's name.
const FAULT_LINES: usize = 3;
const FAULT_LINE_H: f32 = 16.0;
const COPY: f32 = 34.0;
/// The menu settles into place from this far above.
const DROP: f32 = 8.0;
const DROP_SECS: f32 = 0.18;

/// How much the pill writes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DockForm {
    /// Each connected account's name beside its chain.
    #[default]
    Named,
    /// The chains' discs alone.
    Marks,
}

/// The host's name for the account connected on a chain, shown before the
/// chain's own (an ADA Handle) and before the address.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DockName {
    pub family: ChainFamily,
    pub name: String,
}

/// What the menu asks of the host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DockAction {
    /// Open the wallet modal on this chain: its wallets when none is
    /// connected, the account when one is.
    Open(ChainFamily),
    /// Ask this wallet again, after it failed: it is on another network, or
    /// it did not answer.
    Retry { family: ChainFamily, wallet: String },
    /// Put the account's address on the clipboard. The menu says "copied".
    Copy(String),
}

/// How a chain's connection stands, as a disc shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Light {
    Off,
    Asking,
    Live,
    /// Something for the reader to put right.
    Attention,
}

impl Light {
    fn of(chain: &ChainOption) -> Self {
        match &chain.phase {
            // A refusal is the reader's answer: nothing is owed.
            ChainPhase::Idle | ChainPhase::Declined { .. } => Self::Off,
            ChainPhase::Connecting { .. } => Self::Asking,
            ChainPhase::Connected { .. } if chain.sign_in.wants_attention() => Self::Attention,
            ChainPhase::Connected { .. } => Self::Live,
            ChainPhase::Failed { .. } => Self::Attention,
        }
    }

    fn lit(self) -> bool {
        self != Self::Off
    }
}

/// How an account is written: a name in the text face, an address in the mono.
enum Called<'a> {
    Name(&'a str),
    Address(&'a str),
}

fn called<'a>(family: ChainFamily, account: &'a Account, names: &'a [DockName]) -> Called<'a> {
    let given = names.iter().find(|n| n.family == family);
    match (given, &account.label) {
        (Some(given), _) => Called::Name(&given.name),
        (None, Some(label)) => Called::Name(label),
        (None, None) => Called::Address(&account.address),
    }
}

/// The chains a dock shows: those with a bridge. One on the roadmap has no
/// wallet to show.
fn chains(vm: &WalletModalVm) -> impl Iterator<Item = &ChainOption> {
    vm.chains.iter().filter(|c| c.support == Support::Ready)
}

/// The pill: see the [module docs](self).
#[derive(Clone, Copy)]
pub struct WalletDock<'a> {
    vm: &'a WalletModalVm,
    names: &'a [DockName],
    form: DockForm,
}

impl<'a> WalletDock<'a> {
    pub fn new(vm: &'a WalletModalVm) -> Self {
        Self {
            vm,
            names: &[],
            form: DockForm::default(),
        }
    }

    pub fn names(mut self, names: &'a [DockName]) -> Self {
        self.names = names;
        self
    }

    pub fn form(mut self, form: DockForm) -> Self {
        self.form = form;
        self
    }

    /// The text beside `chain`'s disc, fitted: its account's, when connected
    /// and the pill is writing names.
    fn written(&self, p: &Painter, chain: &ChainOption) -> Option<(String, bool)> {
        let (DockForm::Named, ChainPhase::Connected { account, .. }) = (self.form, &chain.phase)
        else {
            return None;
        };
        let size = p.size(TextSize::Base);
        Some(match called(chain.family, account, self.names) {
            Called::Name(name) => (p.fit(name, size, NAME_MAX), false),
            Called::Address(address) => {
                let mono = p.size(TextSize::Sm);
                (fit_address(p, address, mono, NAME_MAX), true)
            }
        })
    }

    /// Whether the pill invites the reader to connect: nothing is on any
    /// chain, and there is room for the word.
    fn invites(&self) -> bool {
        self.form == DockForm::Named && chains(self.vm).all(|c| !Light::of(c).lit())
    }

    /// How wide the pill draws, for a bar laying out its controls.
    pub fn width(&self, p: &Painter) -> f32 {
        self.walk(p, |_, _, _| {})
    }

    /// Visit each chain's disc, at its offset from the pill's left, and answer
    /// the pill's width: the one layout the measure and the draw share.
    fn walk(
        &self,
        p: &Painter,
        mut visit: impl FnMut(f32, &ChainOption, Option<(&str, bool)>),
    ) -> f32 {
        let mut x = PAD;
        let mut gap = 0.0;
        for chain in chains(self.vm) {
            x += gap;
            let written = self.written(p, chain);
            visit(
                x,
                chain,
                written.as_ref().map(|(text, mono)| (text.as_str(), *mono)),
            );
            x += DISC;
            gap = match &written {
                Some((text, mono)) => {
                    x += NAME_GAP + measured(p, text, *mono);
                    NAME_AFTER
                }
                None => DISC_GAP,
            };
        }
        if self.invites() {
            x += NAME_GAP + p.measure(INVITE, p.size(TextSize::Base)).width;
        }
        // Text at the end wants the room a pill's round end takes.
        x + match gap == NAME_AFTER || self.invites() {
            true => PAD * 2.0,
            false => PAD,
        }
    }

    /// Draw the pill across the middle of `rect`, which is its tap area.
    /// `open` is whether its menu is, and holds it pressed. `true` on a tap:
    /// the host's cue to toggle the [`WalletDockMenu`].
    pub fn show(&self, p: &Painter, rect: Rect, open: bool) -> bool {
        let c = p.theme.color;
        let hit = p.interact(rect, true);
        let pill = Rect::new(rect.x, rect.center().y - PILL_H * 0.5, rect.w, PILL_H);
        let fill = match (open || hit.pressed, hit.hover) {
            (true, _) => c.bg_highlight,
            (false, true) => Color::lerp(c.bg_secondary, c.bg_highlight, 0.5),
            (false, false) => c.bg_secondary,
        };
        fill_rounded(pill, PILL_H * 0.5, fill);
        let edge = match open {
            true => c.accent,
            false => c.border,
        };
        stroke_rounded(pill, PILL_H * 0.5, 1.0, edge);
        let mid = pill.center().y;
        let mut end = pill.x;
        self.walk(p, |x, chain, written| {
            let at = vec2(pill.x + x + DISC * 0.5, mid);
            disc(p, at, DISC * 0.5, chain.family, Light::of(chain), fill);
            end = at.x + DISC * 0.5;
            if let Some((text, mono)) = written {
                let tx = end + NAME_GAP;
                match mono {
                    true => p.mono_mid(text, tx, mid, p.size(TextSize::Sm), c.text_primary),
                    false => p.text_mid(text, tx, mid, p.size(TextSize::Base), c.text_primary),
                }
            }
        });
        if self.invites() {
            let size = p.size(TextSize::Base);
            p.text_mid(INVITE, end + NAME_GAP, mid, size, c.text_primary);
        }
        hit.clicked
    }
}

fn measured(p: &Painter, text: &str, mono: bool) -> f32 {
    match mono {
        true => p.measure_mono(text, p.size(TextSize::Sm)).width,
        false => p.measure(text, p.size(TextSize::Base)).width,
    }
}

/// A chain's disc: its mark, lit or hollow, with what its connection is doing
/// on its rim. `ground` is what it sits on, cut round the dot.
fn disc(p: &Painter, at: Vec2, r: f32, family: ChainFamily, light: Light, ground: Color) {
    let c = p.theme.color;
    let tint = chain_tint(&p.theme, family);
    if light.lit() {
        draw_circle(at.x, at.y, r, Color::lerp(c.bg_highlight, tint, 0.3));
        chain_mark(family, at, r * 1.2, tint);
    } else {
        draw_circle_lines(at.x, at.y, r - 1.0, 1.0, c.border);
        chain_mark(family, at, r * 1.1, alpha(c.text_muted, 0.7));
    }
    let turn = p.time() as f32;
    let dot = match light {
        Light::Off => return,
        Light::Asking => {
            draw_arc(at.x, at.y, 32, r - 1.5, turn * 360.0, 1.5, 100.0, tint);
            return;
        }
        Light::Live => c.success,
        Light::Attention => c.warning,
    };
    let rim = at + vec2(r, r) * 0.72;
    draw_circle(rim.x, rim.y, 4.5, ground);
    draw_circle(rim.x, rim.y, 3.0, dot);
}

/// The menu under the pill: open or not, and what it has just copied.
pub struct WalletDockMenu {
    open: bool,
    shown: Animated<f32>,
    /// The chain whose address was copied, and how long that is still said.
    copied: Option<(ChainFamily, f32)>,
}

impl Default for WalletDockMenu {
    fn default() -> Self {
        Self::new()
    }
}

/// One chain's row, measured.
struct MenuRow<'a> {
    chain: &'a ChainOption,
    /// A fault's words, wrapped.
    fault: Vec<String>,
    h: f32,
}

impl WalletDockMenu {
    pub fn new() -> Self {
        Self {
            open: false,
            shown: Animated::new(0.0),
            copied: None,
        }
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn open(&mut self) {
        if !self.open {
            self.open = true;
            self.copied = None;
            self.shown.set(0.0);
            self.shown.to(1.0, DROP_SECS, Ease::CubicOut);
        }
    }

    pub fn close(&mut self) {
        self.open = false;
    }

    /// What a tap on the pill does.
    pub fn toggle(&mut self) {
        match self.open {
            true => self.close(),
            false => self.open(),
        }
    }

    /// Draw the menu from `anchor` (the pill's rect) inside `bounds`, and act
    /// on the frame's tap: one outside the card and the pill closes it, as
    /// does anything that leads to the modal. The host gives it every tap
    /// while it is open. A closed menu draws nothing.
    pub fn show(
        &mut self,
        p: &Painter,
        vm: &WalletModalVm,
        names: &[DockName],
        anchor: Rect,
        bounds: Rect,
        dt: f32,
    ) -> Option<DockAction> {
        if !self.open {
            return None;
        }
        self.shown.update(dt);
        self.copied = self
            .copied
            .map(|(family, left)| (family, left - dt))
            .filter(|(_, left)| *left > 0.0);

        let small = p.size(TextSize::Sm);
        let w = MENU_W.min(bounds.w - 48.0);
        let rows: Vec<MenuRow> = chains(vm)
            .map(|chain| {
                let fault = match &chain.phase {
                    ChainPhase::Failed { message, .. } => {
                        wrap(p, message, small, w - 24.0, FAULT_LINES)
                    }
                    _ => Vec::new(),
                };
                let h = match fault.len() {
                    0 => ROW_H,
                    n => ROW_H + n as f32 * FAULT_LINE_H + 8.0,
                };
                MenuRow { chain, fault, h }
            })
            .collect();
        let h =
            rows.iter().map(|r| r.h).sum::<f32>() + rows.len().saturating_sub(1) as f32 * ROW_GAP;
        let lift = DROP * (1.0 - self.shown.get());
        let from = Rect::new(anchor.x, anchor.y - lift, anchor.w, anchor.h);
        let card = popover(
            p,
            from,
            bounds,
            &PopoverVm {
                title: Some("Connected wallets"),
                content: vec2(w, h),
                side: PopoverSide::Below,
            },
        );
        // The card's anchor is drawn lifted; a tap on the pill is still the
        // pill's own.
        let dismissed = matches!(card.action, Some(PopoverAction::Dismiss))
            && !p.tap.is_some_and(|t| anchor.contains(t));
        let mut action = None;
        let mut y = card.content.y;
        for row in &rows {
            let r = Rect::new(card.content.x, y, card.content.w, row.h);
            let copied = self
                .copied
                .is_some_and(|(family, _)| family == row.chain.family);
            action = action.or(menu_row(p, row, names, r, copied));
            y += row.h + ROW_GAP;
        }
        match &action {
            Some(DockAction::Copy(address)) => {
                let family = rows.iter().find_map(|r| match &r.chain.phase {
                    ChainPhase::Connected { account, .. } if account.address == *address => {
                        Some(r.chain.family)
                    }
                    _ => None,
                });
                self.copied = family.map(|family| (family, COPIED_SECS));
            }
            Some(DockAction::Open(_) | DockAction::Retry { .. }) => self.close(),
            None if dismissed => self.close(),
            None => {}
        }
        action
    }
}

/// One chain in the menu: its wallet and account, and the press that fits how
/// it stands.
fn menu_row(
    p: &Painter,
    row: &MenuRow,
    names: &[DockName],
    r: Rect,
    copied: bool,
) -> Option<DockAction> {
    let c = p.theme.color;
    let chain = row.chain;
    let family = chain.family;
    let tint = chain_tint(&p.theme, family);
    let hit = p.interact(r, true);
    let light = Light::of(chain);
    let base = match light.lit() {
        true => Color::lerp(c.bg_primary, tint, 0.08),
        false => c.bg_primary,
    };
    let lift = match (hit.pressed, hit.hover) {
        (true, _) => 0.8,
        (false, true) => 0.4,
        (false, false) => 0.0,
    };
    let ground = Color::lerp(base, c.bg_highlight, lift);
    fill_rounded(r, 12.0, ground);
    stroke_rounded(
        r,
        12.0,
        1.0,
        match light {
            Light::Off => alpha(c.border, 0.6),
            Light::Attention => alpha(c.warning, 0.5),
            Light::Asking | Light::Live => alpha(tint, 0.4),
        },
    );

    let mid = r.y + ROW_H * 0.5;
    let icon = Rect::new(r.x + 12.0, mid - ICON * 0.5, ICON, ICON);
    match chain.phase.wallet().filter(|_| light.lit()) {
        // The wallet's own icon, with the chain it is connected on beside it.
        Some(key) => {
            let option = chain.wallets.iter().find(|w| w.key == key);
            wallet_icon(p, option, chain.wallet_name(key), icon, 1.0);
            let badge = vec2(icon.right() - 1.0, icon.bottom() - 1.0);
            draw_circle(badge.x, badge.y, 10.0, ground);
            let ink = Color::lerp(c.bg_highlight, tint, 0.3);
            draw_circle(badge.x, badge.y, 8.5, ink);
            chain_mark(family, badge, 11.0, tint);
        }
        None => disc(p, icon.center(), ICON * 0.5, family, light, ground),
    }

    let text_x = icon.right() + 14.0;
    let name_size = p.size(TextSize::Lg);
    let small = p.size(TextSize::Sm);
    let chain_name = family.display_name();
    // What the row ends with, from the right edge in.
    let mut end = r.right() - 12.0;
    let mut action = None;
    let mut on_control = false;
    match &chain.phase {
        ChainPhase::Connected { account, .. } => {
            chevron(vec2(end - 4.0, mid), 5.0, 1.0, c.text_muted);
            end -= 14.0;
            let copy = Rect::new(end - COPY, mid - COPY * 0.5, COPY, COPY);
            let over = p.interact(copy, true);
            on_control = over.clicked;
            if over.hover || over.pressed {
                fill_rounded(copy, 10.0, alpha(c.text_primary, 0.1));
            }
            match copied {
                true => check_badge(copy.center(), 8.0, c.success, c.bg_primary, 1.0),
                false => copy_glyph(copy.center(), c.text_secondary),
            }
            if over.clicked {
                action = Some(DockAction::Copy(account.address.clone()));
            }
            end = copy.x - 6.0;
        }
        ChainPhase::Idle | ChainPhase::Declined { .. } | ChainPhase::Failed { .. } => {
            let failed = match &chain.phase {
                ChainPhase::Failed { wallet, .. } => Some(wallet),
                _ => None,
            };
            let (label, w) = match failed {
                Some(_) => ("Try again", 96.0),
                None => ("Connect", 88.0),
            };
            let press = Rect::new(end - w, mid - 16.0, w, 32.0);
            let pill = match failed {
                Some(_) => Pill::ghost(label).ink(c.warning),
                None => Pill::filled(label),
            };
            if pill.show(p, press) {
                on_control = true;
                action = Some(match failed {
                    Some(wallet) => DockAction::Retry {
                        family,
                        wallet: wallet.clone(),
                    },
                    None => DockAction::Open(family),
                });
            }
            end = press.x - 8.0;
        }
        ChainPhase::Connecting { .. } => {
            let at = vec2(end - 10.0, mid);
            let turn = p.time() as f32 * 360.0;
            draw_circle_lines(at.x, at.y, 8.0, 2.0, alpha(tint, 0.25));
            draw_arc(at.x, at.y, 32, 8.0, turn, 2.0, 100.0, tint);
            end = at.x - 18.0;
        }
    }

    let room = end - text_x;
    let (top, low) = (mid - 10.0, mid + 10.0);
    let heading = |text: &str| {
        p.text_mid(
            &p.fit(text, name_size, room),
            text_x,
            top,
            name_size,
            c.text_primary,
        );
    };
    let under = |text: &str, ink: Color| {
        p.text_mid(&p.fit(text, small, room), text_x, low, small, ink);
    };
    match &chain.phase {
        ChainPhase::Connected { wallet, account } => {
            match called(family, account, names) {
                Called::Name(name) => {
                    heading(name);
                    let cut = fit_address(p, &account.address, small, room);
                    p.mono_mid(&cut, text_x, low, small, c.text_secondary);
                }
                Called::Address(address) => {
                    let mono = p.size(TextSize::Base);
                    let cut = fit_address(p, address, mono, room);
                    p.mono_mid(&cut, text_x, top, mono, c.text_primary);
                    let on = format!("{} · {chain_name}", chain.wallet_name(wallet));
                    under(&on, c.text_secondary);
                }
            };
        }
        ChainPhase::Connecting { wallet } => {
            heading(chain.wallet_name(wallet));
            under("Waiting for the wallet…", c.text_secondary);
        }
        ChainPhase::Failed { wallet, .. } => {
            heading(chain.wallet_name(wallet));
            under(&format!("{chain_name} · not connected"), c.warning);
        }
        ChainPhase::Idle | ChainPhase::Declined { .. } => {
            heading(chain_name);
            under("No wallet connected", c.text_muted);
        }
    }
    let mut y = r.y + ROW_H + FAULT_LINE_H * 0.5 - 4.0;
    for line in &row.fault {
        p.text_mid(line, r.x + 12.0, y, small, c.text_secondary);
        y += FAULT_LINE_H;
    }

    // The row itself opens the modal on the chain, unless a control of its
    // own took the tap.
    match (action, hit.clicked && !on_control) {
        (Some(action), _) => Some(action),
        (None, true) => Some(DockAction::Open(family)),
        (None, false) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wallet_modal::{SignInPhase, WalletOption};

    fn chain(phase: ChainPhase) -> ChainOption {
        ChainOption::ready(
            ChainFamily::Evm,
            vec![WalletOption::new("io.rabby", "Rabby")],
        )
        .with_phase(phase)
    }

    fn connected() -> ChainPhase {
        ChainPhase::Connected {
            wallet: "io.rabby".into(),
            account: Account::new("0x1f"),
        }
    }

    #[test]
    fn a_disc_says_how_its_connection_stands() {
        assert_eq!(Light::of(&chain(ChainPhase::Idle)), Light::Off);
        let refused = ChainPhase::Declined {
            wallet: "io.rabby".into(),
        };
        assert_eq!(Light::of(&chain(refused)), Light::Off);
        assert_eq!(Light::of(&chain(connected())), Light::Live);
        let owed = chain(connected()).with_sign_in(SignInPhase::Offered);
        assert_eq!(Light::of(&owed), Light::Attention);
        let wrong_network = ChainPhase::Failed {
            wallet: "io.rabby".into(),
            message: "on another network".into(),
        };
        assert_eq!(Light::of(&chain(wrong_network)), Light::Attention);
    }

    /// The reader's own name for a wallet, then the chain's, then the address.
    #[test]
    fn an_account_goes_by_the_name_the_reader_knows() {
        let bare = Account::new("0x1f");
        let labelled = Account::new("0x1f").with_label("example.eth");
        let given = [DockName {
            family: ChainFamily::Evm,
            name: "Vault".into(),
        }];
        let says = |account: &Account, names: &[DockName]| match called(
            ChainFamily::Evm,
            account,
            names,
        ) {
            Called::Name(name) => format!("name {name}"),
            Called::Address(address) => format!("address {address}"),
        };
        assert_eq!(says(&labelled, &given), "name Vault");
        assert_eq!(says(&labelled, &[]), "name example.eth");
        assert_eq!(says(&bare, &[]), "address 0x1f");
        // Another chain's name is not this account's.
        let cardano = [DockName {
            family: ChainFamily::Cardano,
            name: "Vault".into(),
        }];
        assert_eq!(says(&bare, &cardano), "address 0x1f");
    }

    #[test]
    fn a_chain_on_the_roadmap_has_no_disc() {
        let vm = WalletModalVm::new(vec![
            chain(ChainPhase::Idle),
            ChainOption::soon(ChainFamily::Solana),
        ]);
        let shown: Vec<ChainFamily> = chains(&vm).map(|c| c.family).collect();
        assert_eq!(shown, [ChainFamily::Evm]);
    }

    #[test]
    fn the_pill_toggles_its_menu() {
        let mut menu = WalletDockMenu::new();
        menu.toggle();
        assert!(menu.is_open());
        menu.toggle();
        assert!(!menu.is_open());
    }
}
