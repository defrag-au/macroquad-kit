//! [`CallDriver`] — an `evm_core` prepared call, carried out over the miniquad
//! EVM bridge: the contract's checks, the dry run as the signer, the send, the
//! receipt and the read-back, each a fire-and-poll request advanced once a
//! frame.
//!
//! The steps are `evm_core::Run`'s; this is only the host that performs its
//! effects. So a holder moving a token (`evm_core::erc721::transfer`) and an
//! owner setting a provenance hash drive the same code, and the decisions —
//! already done, blocked, wrong wallet, reverted — are tested in `evm-core`
//! without a browser.
//!
//! ## The wallet does the reading
//!
//! Every read goes through the connected wallet's own node (`eth_call`), as
//! the send does, so there is no RPC endpoint to configure and no second view
//! of the chain to disagree with the wallet's. The consequence is that nothing
//! is read before a wallet is connected: the driver waits in
//! [`Phase::Connect`] until [`CallDriver::account`] reports one, then starts.
//!
//! ## The chain is the host's
//!
//! The driver does not check which chain the wallet is on. Put the
//! [`crate::EvmHost`] the account comes from on the call's chain
//! ([`crate::EvmHost::expect_chain`]), and it refuses to report a connection
//! anywhere else.
//!
//! ## The receipt is polled, and the polling gives up
//!
//! Every [`RECEIPT_EVERY_SECS`] until [`RECEIPT_GIVE_UP_SECS`] after the send;
//! then the run is `Unconfirmed` — sent, not seen mined — never "mined, but…".
//! [`CallDriver::restart`] reads the contract again, which is how a slow
//! transaction is told apart from a dropped one.

use evm_core::batch::SendCalls;
use evm_core::prepared::{Effect, Event, Phase, Slot};
use evm_core::{Address, HexData, PreparedCall, Run, TransactionRequest, TxHash};
use wallet_miniquad::evm;
use wallet_miniquad::{FailureKind, PollResultDetailed, ReqId};

use crate::evm::MiniquadEvmBridge;

/// Seconds between receipt reads.
pub const RECEIPT_EVERY_SECS: f64 = 2.0;
/// Seconds after the send before the receipt stops being read.
pub const RECEIPT_GIVE_UP_SECS: f64 = 180.0;

/// What the driver needs from an EVM bridge, beyond connecting.
pub trait EvmCallBridge {
    /// `eth_sendTransaction`; on ok, the hash.
    fn send_transaction(&mut self, request: &TransactionRequest) -> ReqId;
    /// `eth_call` at the latest block; on ok, the result hex.
    fn call(&mut self, request: &TransactionRequest) -> ReqId;
    /// `eth_getTransactionReceipt`; on ok, the receipt's JSON or `null`.
    fn transaction_receipt(&mut self, tx: &TxHash) -> ReqId;
    /// EIP-5792 `wallet_getCapabilities`; on ok, the capabilities' JSON. A
    /// wallet without the method fails it.
    fn capabilities(&mut self, account: &Address, chain_id: u64) -> ReqId;
    /// EIP-5792 `wallet_sendCalls`; on ok, the batch's id as JSON.
    fn send_calls(&mut self, calls: &SendCalls) -> ReqId;
    /// EIP-5792 `wallet_getCallsStatus`; on ok, the status's JSON.
    fn calls_status(&mut self, id: &str) -> ReqId;
    fn poll(&mut self, req: ReqId) -> PollResultDetailed;
    fn cancel(&mut self, req: ReqId);
}

impl EvmCallBridge for MiniquadEvmBridge {
    fn send_transaction(&mut self, request: &TransactionRequest) -> ReqId {
        evm::send_transaction(request)
    }
    fn call(&mut self, request: &TransactionRequest) -> ReqId {
        evm::call(request)
    }
    fn transaction_receipt(&mut self, tx: &TxHash) -> ReqId {
        evm::transaction_receipt(tx)
    }
    fn capabilities(&mut self, account: &Address, chain_id: u64) -> ReqId {
        evm::capabilities(account, chain_id)
    }
    fn send_calls(&mut self, calls: &SendCalls) -> ReqId {
        evm::send_calls(calls)
    }
    fn calls_status(&mut self, id: &str) -> ReqId {
        evm::calls_status(id)
    }
    fn poll(&mut self, req: ReqId) -> PollResultDetailed {
        evm::poll(req)
    }
    fn cancel(&mut self, req: ReqId) {
        evm::cancel(req)
    }
}

/// The receipt being waited for.
struct Watch {
    tx: TxHash,
    req: Option<ReqId>,
    /// When the next read is due, in the host's clock.
    next_at: f64,
    give_up_at: f64,
}

/// A prepared call being carried out. See the [module docs](self).
pub struct CallDriver<B: EvmCallBridge = MiniquadEvmBridge> {
    bridge: B,
    call: PreparedCall,
    /// Started once a wallet is connected: reads go through it.
    run: Option<Run>,
    account: Option<Address>,
    reads: Vec<(Slot, ReqId)>,
    send: Option<ReqId>,
    watch: Option<Watch>,
    /// What the run asked for that is still to be issued: a receipt watch
    /// needs the clock, which only [`CallDriver::update`] has.
    queued: Vec<Effect>,
}

impl CallDriver<MiniquadEvmBridge> {
    pub fn new(call: PreparedCall) -> Self {
        Self::with_bridge(MiniquadEvmBridge, call)
    }
}

impl<B: EvmCallBridge> CallDriver<B> {
    pub fn with_bridge(bridge: B, call: PreparedCall) -> Self {
        Self {
            bridge,
            call,
            run: None,
            account: None,
            reads: Vec::new(),
            send: None,
            watch: None,
            queued: Vec::new(),
        }
    }

    pub fn call(&self) -> &PreparedCall {
        &self.call
    }

    /// Where the call is. [`Phase::Connect`] until a wallet is reported.
    pub fn phase(&self) -> &Phase {
        const CONNECT: &Phase = &Phase::Connect;
        self.run.as_ref().map_or(CONNECT, Run::phase)
    }

    /// The wallet's account, as [`crate::EvmHost::reported_address`] gives it —
    /// call it every frame; only a change does anything. `None` (no wallet, or
    /// one that dropped every account) leaves the run where it is: there is no
    /// step to undo, and a wallet coming back reports again.
    pub fn account(&mut self, reported: Option<&str>) {
        let Some(address) = reported.and_then(|raw| Address::parse(raw).ok()) else {
            return;
        };
        if self.account.as_ref() == Some(&address) {
            return;
        }
        self.account = Some(address.clone());
        let effects = match self.run.as_mut() {
            Some(run) => run.handle(Event::Account(address)),
            None => {
                let (mut run, mut effects) = Run::new(self.call.clone());
                effects.extend(run.handle(Event::Account(address)));
                self.run = Some(run);
                effects
            }
        };
        self.queued.extend(effects);
    }

    /// The reader pressed Send.
    pub fn send(&mut self) {
        self.event(Event::Send);
    }

    /// Read the contract again: Try again, or the check after `Unconfirmed`.
    pub fn restart(&mut self) {
        self.cancel_reads();
        if let Some(run) = self.run.as_mut() {
            let effects = run.restart();
            if !effects.is_empty() {
                // A restart that went ahead has nothing in flight to keep.
                self.watch = None;
            }
            self.queued.extend(effects);
        }
    }

    /// Advance every request in flight, at `now` (seconds, the host's clock).
    pub fn update(&mut self, now: f64) {
        for effect in std::mem::take(&mut self.queued) {
            self.perform(effect, now);
        }
        self.poll_reads();
        self.poll_send();
        self.poll_watch(now);
    }

    fn event(&mut self, event: Event) {
        if let Some(run) = self.run.as_mut() {
            let effects = run.handle(event);
            self.queued.extend(effects);
        }
    }

    fn perform(&mut self, effect: Effect, now: f64) {
        match effect {
            Effect::Call { slot, request } => {
                let req = self.bridge.call(&request);
                self.reads.push((slot, req));
            }
            Effect::Send(request) => {
                self.send = Some(self.bridge.send_transaction(&request));
            }
            Effect::WatchReceipt(tx) => {
                self.watch = Some(Watch {
                    tx,
                    req: None,
                    next_at: now + RECEIPT_EVERY_SECS,
                    give_up_at: now + RECEIPT_GIVE_UP_SECS,
                });
            }
        }
    }

    fn poll_reads(&mut self) {
        let mut answered = Vec::new();
        let mut index = 0;
        while index < self.reads.len() {
            let (slot, req) = self.reads[index];
            match self.bridge.poll(req) {
                PollResultDetailed::Pending => index += 1,
                PollResultDetailed::Ok { data } => {
                    self.reads.swap_remove(index);
                    let result = HexData::new(data.trim().trim_matches('"'))
                        .map_err(|e| format!("the node answered {data:?}, not hex ({e})"));
                    answered.push(Event::Read { slot, result });
                }
                PollResultDetailed::Err { data, .. } => {
                    self.reads.swap_remove(index);
                    answered.push(Event::Read {
                        slot,
                        result: Err(data),
                    });
                }
            }
        }
        for event in answered {
            self.event(event);
        }
    }

    fn poll_send(&mut self) {
        let Some(req) = self.send else { return };
        let event = match self.bridge.poll(req) {
            PollResultDetailed::Pending => return,
            PollResultDetailed::Ok { data } => match evm::parse_tx_hash(&data) {
                Ok(tx) => Event::Sent(tx),
                Err(e) => Event::SendFailed(format!(
                    "The wallet answered {data:?}, which is not a transaction hash ({e})."
                )),
            },
            PollResultDetailed::Err {
                kind: FailureKind::Declined,
                ..
            } => Event::Declined,
            PollResultDetailed::Err { data, .. } => Event::SendFailed(data),
        };
        self.send = None;
        self.event(event);
    }

    fn poll_watch(&mut self, now: f64) {
        let Some(watch) = self.watch.as_mut() else {
            return;
        };
        let Some(req) = watch.req else {
            if now >= watch.give_up_at {
                self.watch = None;
                self.event(Event::ReceiptTimedOut);
            } else if now >= watch.next_at {
                watch.req = Some(self.bridge.transaction_receipt(&watch.tx));
            }
            return;
        };
        let receipt = match self.bridge.poll(req) {
            PollResultDetailed::Pending => return,
            PollResultDetailed::Ok { data } => evm::parse_receipt(&data).ok().flatten(),
            // A failed read is a read to try again, not the transaction failing.
            PollResultDetailed::Err { .. } => None,
        };
        watch.req = None;
        watch.next_at = now + RECEIPT_EVERY_SECS;
        if let Some(receipt) = receipt {
            self.watch = None;
            self.event(Event::Receipt(receipt.outcome()));
        }
    }

    fn cancel_reads(&mut self) {
        for (_, req) in std::mem::take(&mut self.reads) {
            self.bridge.cancel(req);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use evm_core::U256;
    use evm_core::erc721;

    use super::*;

    const CONTRACT: &str = "0x7980aa64093853cb78c927e05b88fed96e945f81";
    const HOLDER: &str = "0x61040e143a77f165ba44543af4a079f2c809d14b";
    const VAULT: &str = "0x7b9a5c8113f85d2d4070706c31c421b485aa97ea";
    const OTHER: &str = "0x09d540a877a1bd07e4808e54e9de33e634cd5119";

    /// A wallet whose node answers `ownerOf` with `owner`, and whose send and
    /// receipt answers are set by the test.
    #[derive(Default)]
    struct FakeWallet {
        next: i32,
        owner: String,
        answers: HashMap<i32, PollResultDetailed>,
        sent: Vec<TransactionRequest>,
        receipts_asked: u32,
        receipt: Option<String>,
        send_answer: Option<PollResultDetailed>,
    }

    impl FakeWallet {
        fn holding(owner: &str) -> Self {
            Self {
                owner: owner.to_string(),
                ..Self::default()
            }
        }

        fn id(&mut self) -> ReqId {
            self.next += 1;
            ReqId(self.next)
        }

        fn word(address: &str) -> String {
            format!("0x{}{}", "0".repeat(24), &address[2..])
        }
    }

    impl EvmCallBridge for FakeWallet {
        fn send_transaction(&mut self, request: &TransactionRequest) -> ReqId {
            self.sent.push(request.clone());
            let id = self.id();
            let answer = self.send_answer.clone().unwrap_or(PollResultDetailed::Ok {
                data: format!("\"0x{}\"", "ab".repeat(32)),
            });
            self.answers.insert(id.0, answer);
            id
        }
        fn call(&mut self, request: &TransactionRequest) -> ReqId {
            let id = self.id();
            // A dry run (with a sender) returns nothing; a read returns the owner.
            let data = match request.from {
                Some(_) => "0x".to_string(),
                None => Self::word(&self.owner),
            };
            self.answers.insert(id.0, PollResultDetailed::Ok { data });
            id
        }
        fn transaction_receipt(&mut self, _tx: &TxHash) -> ReqId {
            self.receipts_asked += 1;
            let id = self.id();
            let data = self.receipt.clone().unwrap_or_else(|| "null".into());
            self.answers.insert(id.0, PollResultDetailed::Ok { data });
            id
        }
        // A driver carries one call: it never batches.
        fn capabilities(&mut self, _account: &Address, _chain_id: u64) -> ReqId {
            unreachable!("a CallDriver does not ask for capabilities")
        }
        fn send_calls(&mut self, _calls: &SendCalls) -> ReqId {
            unreachable!("a CallDriver does not send batches")
        }
        fn calls_status(&mut self, _id: &str) -> ReqId {
            unreachable!("a CallDriver does not read batches")
        }
        fn poll(&mut self, req: ReqId) -> PollResultDetailed {
            self.answers
                .remove(&req.0)
                .unwrap_or(PollResultDetailed::Pending)
        }
        fn cancel(&mut self, req: ReqId) {
            self.answers.remove(&req.0);
        }
    }

    fn transfer() -> PreparedCall {
        erc721::transfer(
            4663,
            &Address::parse(CONTRACT).unwrap(),
            &Address::parse(HOLDER).unwrap(),
            &Address::parse(VAULT).unwrap(),
            &U256::from_u64(7),
            "MadJacket #7",
        )
    }

    /// Frames until the phase stops changing.
    fn settle(driver: &mut CallDriver<FakeWallet>, now: f64) {
        for _ in 0..6 {
            driver.update(now);
        }
    }

    #[test]
    fn nothing_is_read_until_a_wallet_is_connected() {
        let mut driver = CallDriver::with_bridge(FakeWallet::holding(HOLDER), transfer());
        settle(&mut driver, 0.0);
        assert_eq!(driver.phase(), &Phase::Connect);
        assert_eq!(driver.bridge.next, 0, "no request was made");
    }

    #[test]
    fn a_holders_move_goes_from_connect_to_done() {
        let mut driver = CallDriver::with_bridge(FakeWallet::holding(HOLDER), transfer());
        driver.account(Some(HOLDER));
        settle(&mut driver, 0.0);
        assert_eq!(driver.phase(), &Phase::Ready, "checked and dry-run");

        driver.send();
        settle(&mut driver, 0.0);
        assert!(matches!(driver.phase(), Phase::Mining(_)));
        assert_eq!(
            driver.bridge.sent[0].from.as_ref().map(Address::as_str),
            Some(HOLDER),
            "sent by the holder"
        );

        // Not mined at the first read; mined at the second, and the token
        // reads as the vault's afterwards.
        settle(&mut driver, RECEIPT_EVERY_SECS);
        assert_eq!(driver.bridge.receipts_asked, 1);
        assert!(matches!(driver.phase(), Phase::Mining(_)));
        driver.bridge.receipt = Some(format!(
            r#"{{"transactionHash":"0x{}","status":"0x1"}}"#,
            "ab".repeat(32)
        ));
        driver.bridge.owner = VAULT.into();
        settle(&mut driver, RECEIPT_EVERY_SECS * 2.0);
        assert!(
            matches!(driver.phase(), Phase::Done(_)),
            "{:?}",
            driver.phase()
        );
    }

    #[test]
    fn another_account_is_named_and_switching_carries_on() {
        let mut driver = CallDriver::with_bridge(FakeWallet::holding(HOLDER), transfer());
        driver.account(Some(OTHER));
        settle(&mut driver, 0.0);
        assert!(matches!(driver.phase(), Phase::WrongSigner(a) if a.as_str() == OTHER));
        driver.account(Some(HOLDER));
        settle(&mut driver, 0.0);
        assert_eq!(driver.phase(), &Phase::Ready);
    }

    #[test]
    fn a_token_already_moved_away_is_blocked() {
        let mut driver = CallDriver::with_bridge(FakeWallet::holding(OTHER), transfer());
        driver.account(Some(HOLDER));
        settle(&mut driver, 0.0);
        assert!(matches!(driver.phase(), Phase::Blocked(_)));
    }

    #[test]
    fn a_refusal_in_the_wallet_goes_back_to_ready() {
        let mut wallet = FakeWallet::holding(HOLDER);
        wallet.send_answer = Some(PollResultDetailed::Err {
            data: "User rejected the request.".into(),
            kind: FailureKind::Declined,
        });
        let mut driver = CallDriver::with_bridge(wallet, transfer());
        driver.account(Some(HOLDER));
        settle(&mut driver, 0.0);
        driver.send();
        settle(&mut driver, 0.0);
        assert_eq!(driver.phase(), &Phase::Ready);
    }

    #[test]
    fn a_receipt_never_seen_is_unconfirmed_and_a_restart_reads_again() {
        let mut driver = CallDriver::with_bridge(FakeWallet::holding(HOLDER), transfer());
        driver.account(Some(HOLDER));
        settle(&mut driver, 0.0);
        driver.send();
        settle(&mut driver, 0.0);
        let mut now = 0.0;
        while now <= RECEIPT_GIVE_UP_SECS {
            now += RECEIPT_EVERY_SECS;
            settle(&mut driver, now);
        }
        assert!(matches!(driver.phase(), Phase::Unconfirmed(_)));

        // It landed after all: reading the contract again says so.
        driver.bridge.owner = VAULT.into();
        driver.restart();
        settle(&mut driver, now);
        assert_eq!(driver.phase(), &Phase::AlreadyDone);
    }

    #[test]
    fn a_reverted_transaction_fails_with_its_hash() {
        let mut driver = CallDriver::with_bridge(FakeWallet::holding(HOLDER), transfer());
        driver.account(Some(HOLDER));
        settle(&mut driver, 0.0);
        driver.send();
        settle(&mut driver, 0.0);
        driver.bridge.receipt = Some(format!(
            r#"{{"transactionHash":"0x{}","status":"0x0"}}"#,
            "ab".repeat(32)
        ));
        settle(&mut driver, RECEIPT_EVERY_SECS);
        assert!(matches!(driver.phase(), Phase::Failed { tx: Some(_), .. }));
    }
}
