use super::*;
use crate::solana::{
    signature, Balance, InterpretSol, InterpretedSol, Pending, PrepareRequest, Review, SendIntent,
    Status, SubmitRequest,
};
use serde::Deserialize;

const PREFIX: &str = "bartender.solana.v1/";
const CONNECTED: &str = "bartender.solana.connection";

#[derive(Clone, Debug, Deserialize, Serialize)]
pub(super) struct LedgerEntry {
    pub pending: Pending,
    pub status: Status,
    pub observed_at: u64,
    pub submit_error: Option<String>,
}

impl LedgerEntry {
    pub fn key(&self) -> String {
        format!("{PREFIX}{}", self.pending.signature)
    }
}

#[derive(Debug, Default)]
pub(super) struct SolanaState {
    pub account: Option<String>,
    pub connecting: bool,
    pub in_conversation: bool,
    pub draft: Option<SendIntent>,
    pub balance: Read<Balance>,
    pub wallet_error: Option<String>,
    pub entries: Vec<LedgerEntry>,
    pub tracking_error: Option<String>,
    pub tracking: bool,
    waiting: bool,
}

impl SolanaState {
    pub fn reset_order(&mut self) {
        self.in_conversation = false;
        self.draft = None;
    }
}

job!(pub(super) SolInit, SOL_INIT, (), (Vec<LedgerEntry>, bool));
job!(pub(super) SolConnectJob, SOL_CONNECT, bool, String);
job!(pub(super) SolDraftJob, SOL_DRAFT, InterpretSol, InterpretedSol);
job!(pub(super) SolReviewJob, SOL_REVIEW, PrepareRequest, Review);
job!(pub(super) SolSendJob, SOL_SEND, Review, LedgerEntry);
job!(pub(super) SolTrackJob, SOL_TRACK, Vec<LedgerEntry>, (Vec<LedgerEntry>, Option<String>));
job!(pub(super) SolTickJob, SOL_TICK, (), ());
job!(pub(super) SolBalanceJob, SOL_BALANCE, String, (String, Result<Balance, String>));

pub(super) fn register(ctx: &fission::build::BuildCtxHandle<AppState>) {
    ctx.register::<Loaded, _>(reduce!(loaded));
    ctx.register::<LedgerFailed, _>(reduce!(ledger_failed));
    ctx.register::<WalletRestored, _>(reduce!(wallet_restored));
    ctx.register::<WalletConnectedSol, _>(reduce!(wallet_connected));
    ctx.register::<WalletFailedSol, _>(reduce!(wallet_failed));
    ctx.register::<Drafted, _>(reduce!(drafted));
    ctx.register::<DraftFailed, _>(reduce!(draft_failed));
    ctx.register::<SolReviewed, _>(reduce!(reviewed));
    ctx.register::<SolSubmitted, _>(reduce!(submitted));
    ctx.register::<SolSignFailed, _>(reduce!(sign_failed));
    ctx.register::<Tracked, _>(reduce!(tracked));
    ctx.register::<Ticked, _>(reduce!(ticked));
    ctx.register::<BalanceRead, _>(reduce!(balance_read));
}

pub(super) fn startup(ctx: &mut ReducerContext<AppState>) {
    ctx.effects
        .app(SOL_INIT, ())
        .on_ok(Loaded.into())
        .on_err(LedgerFailed.into());
}

pub(super) async fn load() -> Result<(Vec<LedgerEntry>, bool), String> {
    let storage = history::storage()?;
    let mut entries = Vec::new();
    for index in 0..storage
        .length()
        .map_err(|_| "Could not read saved Solana transfers.")?
    {
        let key = storage
            .key(index)
            .map_err(|_| "Could not read the Solana Chalkboard.")?;
        let Some(key) = key.filter(|key| key.starts_with(PREFIX)) else {
            continue;
        };
        let raw = storage
            .get_item(&key)
            .map_err(|_| "Could not read a saved Solana transfer.")?;
        if let Some(entry) = raw
            .and_then(|value| serde_json::from_str::<LedgerEntry>(&value).ok())
            .filter(|entry| entry.key() == key && signature(&entry.pending.signature).is_ok())
        {
            entries.push(entry);
        }
    }
    entries.sort_by_key(|entry| std::cmp::Reverse(entry.observed_at));
    let connected = storage.get_item(CONNECTED).ok().flatten().is_some();
    Ok((entries, connected))
}

fn save(entry: &LedgerEntry) -> Result<(), String> {
    let raw = serde_json::to_string(entry).map_err(|_| "Could not encode the Solana order.")?;
    let storage = history::storage()?;
    storage
        .set_item(&entry.key(), &raw)
        .map_err(|_| "Could not save the Solana signature to the Chalkboard.".into())
}

pub(super) async fn sign_and_submit(review: Review) -> Result<LedgerEntry, String> {
    history::storage()?;
    post::<()>("/api/solana/check", &review).await?;
    let signed_transaction = super::phantom::sign(&review).await?;
    let signature = signed_transaction
        .get(1..65)
        .ok_or("Phantom omitted its signature.")?;
    let pending = Pending {
        review,
        signature: bs58::encode(signature).into_string(),
    };
    let mut entry = LedgerEntry {
        pending: pending.clone(),
        status: Status::Pending,
        observed_at: now(),
        submit_error: None,
    };
    // Persist before broadcast so a reload during RPC submission can resume
    // by signature, with no repeat signing or sending.
    save(&entry)?;
    let request = SubmitRequest {
        pending,
        signed_transaction,
    };
    if let Err(error) = post::<()>("/api/solana/submit", &request).await {
        entry.submit_error = Some(error);
        let _ = save(&entry);
    }
    Ok(entry)
}

pub(super) async fn track(
    mut entries: Vec<LedgerEntry>,
) -> Result<(Vec<LedgerEntry>, Option<String>), String> {
    let mut error = None;
    for entry in &mut entries {
        match post::<Status>("/api/solana/status", &entry.pending).await {
            Ok(status) => {
                if status.terminal() {
                    entry.submit_error = None;
                }
                entry.status = status;
                if let Err(reason) = save(entry) {
                    error = Some(reason);
                }
            }
            Err(reason) => error = Some(reason),
        }
    }
    Ok((entries, error))
}

pub(super) async fn delay() -> Result<(), String> {
    let window = web_sys::window().ok_or("Browser window unavailable.")?;
    let timer = js_sys::Promise::new(&mut |resolve, reject| {
        if window
            .set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, 5000)
            .is_err()
        {
            let _ = reject.call0(&wasm_bindgen::JsValue::NULL);
        }
    });
    wasm_bindgen_futures::JsFuture::from(timer)
        .await
        .map_err(|_| "Could not schedule the next Solana status check.")?;
    Ok(())
}

pub(super) async fn read_balance(
    address: String,
) -> Result<(String, Result<Balance, String>), String> {
    let balance = get(&format!("/api/solana/balance?address={address}")).await;
    Ok((address, balance))
}

#[fission_reducer(Loaded)]
fn loaded(state: &mut AppState, ctx: &mut ReducerContext<AppState>) {
    if let Some((entries, connected)) = ctx.input.job_ok(SOL_INIT) {
        for entry in entries {
            if !state
                .solana
                .entries
                .iter()
                .any(|current| current.key() == entry.key())
            {
                state.solana.entries.push(entry);
            }
        }
        refresh(state, RefreshSol, ctx);
        if connected && state.solana.account.is_none() && !state.solana.connecting {
            ctx.effects
                .app(SOL_CONNECT, true)
                .on_ok(WalletRestored.into());
        }
    }
}

#[fission_reducer(WalletRestored)]
fn wallet_restored(state: &mut AppState, ctx: &mut ReducerContext<AppState>) {
    if state.solana.connecting || state.solana.account.is_some() {
        return;
    }
    if let Some(address) = ctx.input.job_ok(SOL_CONNECT) {
        state.solana.account = Some(address);
        refresh_balance(state, RefreshSolBalance, ctx);
    }
}

#[fission_reducer(ConnectSol)]
pub(super) fn connect(state: &mut AppState, ctx: &mut ReducerContext<AppState>) {
    if state.solana.connecting || matches!(state.stage, Stage::SigningSolana(_)) {
        return;
    }
    state.solana.connecting = true;
    state.solana.wallet_error = None;
    ctx.effects
        .app(SOL_CONNECT, false)
        .on_ok(WalletConnectedSol.into())
        .on_err(WalletFailedSol.into());
}

#[fission_reducer(WalletConnectedSol)]
fn wallet_connected(state: &mut AppState, ctx: &mut ReducerContext<AppState>) {
    state.solana.connecting = false;
    if let Some(address) = ctx.input.job_ok(SOL_CONNECT) {
        state.solana.account = Some(address.clone());
        if let Ok(storage) = history::storage() {
            let _ = storage.set_item(CONNECTED, &address);
        }
        refresh_balance(state, RefreshSolBalance, ctx);
        if matches!(state.stage, Stage::Draft) && state.solana.draft.is_some() {
            quote(state, ctx);
        }
    }
}

#[fission_reducer(WalletFailedSol)]
fn wallet_failed(state: &mut AppState, ctx: &mut ReducerContext<AppState>) {
    state.solana.connecting = false;
    state.solana.wallet_error = ctx.input.job_err(SOL_CONNECT);
    if matches!(state.stage, Stage::Draft) && state.solana.in_conversation {
        state.error = state.solana.wallet_error.clone();
    }
}

#[fission_reducer(RefreshSolBalance)]
pub(super) fn refresh_balance(state: &mut AppState, ctx: &mut ReducerContext<AppState>) {
    if let Some(address) = &state.solana.account {
        state.solana.balance = Read::Loading;
        ctx.effects
            .app(SOL_BALANCE, address.clone())
            .on_ok(BalanceRead.into());
    }
}

#[fission_reducer(BalanceRead)]
fn balance_read(state: &mut AppState, ctx: &mut ReducerContext<AppState>) {
    if let Some((address, result)) = ctx.input.job_ok(SOL_BALANCE) {
        if state.solana.account.as_deref() == Some(address.as_str()) {
            state.solana.balance = match result {
                Ok(balance) => Read::Ready(balance),
                Err(error) => Read::Failed(error),
            };
        }
    }
}

pub(super) fn prepare_order(state: &mut AppState, ctx: &mut ReducerContext<AppState>) {
    prepare_with_evidence(state, ctx, None);
}

pub(super) fn prepare_with_evidence(
    state: &mut AppState,
    ctx: &mut ReducerContext<AppState>,
    evidence: Option<String>,
) {
    if state.text.trim().is_empty() {
        if state.solana.draft.is_some() {
            if state.solana.account.is_some() {
                quote(state, ctx)
            } else {
                connect(state, ConnectSol, ctx)
            }
        }
        return;
    }
    if !state.solana.in_conversation {
        state.solana.in_conversation = true;
    }
    let mut turns: Vec<String> = state
        .conversation
        .iter()
        .filter_map(|turn| turn.evidence.clone())
        .collect();
    let message = state.text.trim().to_owned();
    let evidence = evidence.unwrap_or_else(|| message.clone());
    turns.push(evidence.clone());
    if turns.iter().map(String::len).sum::<usize>() + turns.len() > 4096 {
        state.error = Some("Start a new order with the current transfer details.".into());
        return;
    }
    state
        .conversation
        .push(OrderTurn::resolved(message, Some(evidence)));
    state.solana.draft = None;
    state.paused_review = None;
    state.text.clear();
    state.error = None;
    state.stage = Stage::Interpreting;
    conversation::show_latest(ctx);
    let request = InterpretSol {
        turns,
        model: state.model.clone(),
    };
    ctx.effects
        .app(SOL_DRAFT, request)
        .on_ok(Drafted.into())
        .on_err(DraftFailed.into());
}

#[fission_reducer(Drafted)]
fn drafted(state: &mut AppState, ctx: &mut ReducerContext<AppState>) {
    state.stage = Stage::Draft;
    match ctx.input.job_ok(SOL_DRAFT) {
        Some(InterpretedSol::Send(intent)) => {
            state.solana.draft = Some(intent);
            if state.solana.account.is_some() {
                quote(state, ctx);
            }
        }
        Some(InterpretedSol::Clarify(question)) => {
            if let Some(turn) = state.conversation.last_mut() {
                turn.solana_question = Some(question);
            }
        }
        None => {}
    }
    conversation::show_latest(ctx);
}

fn quote(state: &mut AppState, ctx: &mut ReducerContext<AppState>) {
    if let (Some(intent), Some(signer)) = (state.solana.draft.clone(), state.solana.account.clone())
    {
        state.stage = Stage::Quoting;
        state.error = None;
        ctx.effects
            .app(SOL_REVIEW, PrepareRequest { intent, signer })
            .on_ok(SolReviewed.into())
            .on_err(DraftFailed.into());
    }
}

pub(super) fn can_review_expired(state: &AppState, entry: &LedgerEntry) -> bool {
    matches!(entry.status, Status::Expired)
        && matches!(state.stage, Stage::Draft)
        && state.solana.account.as_deref() == Some(entry.pending.review.signer.as_str())
        && !state.solana.connecting
        && state.solana.draft.is_none()
        && state.pending_quote.is_none()
        && state.conversation.is_empty()
        && state.text.trim().is_empty()
}

#[fission_reducer(ReviewExpiredSol)]
pub(super) fn review_expired(
    state: &mut AppState,
    signature: String,
    ctx: &mut ReducerContext<AppState>,
) {
    let Some(entry) = state
        .solana
        .entries
        .iter()
        .find(|entry| entry.pending.signature == signature && can_review_expired(state, entry))
    else {
        return;
    };
    state.solana.draft = Some(entry.pending.review.intent.clone());
    state.solana.in_conversation = true;
    ctx.effects.navigate(tavern::Page::Order.path());
    quote(state, ctx);
}

#[fission_reducer(DraftFailed)]
fn draft_failed(state: &mut AppState, ctx: &mut ReducerContext<AppState>) {
    state.stage = Stage::Draft;
    state.error = ctx
        .input
        .job_err(SOL_DRAFT)
        .or_else(|| ctx.input.job_err(SOL_REVIEW));
}

#[fission_reducer(SolReviewed)]
fn reviewed(state: &mut AppState, ctx: &mut ReducerContext<AppState>) {
    if let Some(review) = ctx.input.job_ok(SOL_REVIEW) {
        state.stage = Stage::ReviewingSolana(review);
        conversation::show_review(ctx);
    }
}

#[fission_reducer(RequoteSol)]
pub(super) fn requote(state: &mut AppState, ctx: &mut ReducerContext<AppState>) {
    if matches!(state.stage, Stage::ReviewingSolana(_)) {
        quote(state, ctx);
    }
}

#[fission_reducer(EditSol)]
pub(super) fn edit(state: &mut AppState) {
    if matches!(state.stage, Stage::ReviewingSolana(_)) {
        state.stage = Stage::Draft;
        state.error = None;
    }
}

#[fission_reducer(SignSol)]
pub(super) fn sign(state: &mut AppState, ctx: &mut ReducerContext<AppState>) {
    if let Stage::ReviewingSolana(review) = &state.stage {
        let review = review.clone();
        state.stage = Stage::SigningSolana(review.clone());
        state.error = None;
        ctx.effects
            .app(SOL_SEND, review)
            .on_ok(SolSubmitted.into())
            .on_err(SolSignFailed.into());
    }
}

#[fission_reducer(SolSignFailed)]
fn sign_failed(state: &mut AppState, ctx: &mut ReducerContext<AppState>) {
    if let Stage::SigningSolana(review) = &state.stage {
        state.stage = Stage::ReviewingSolana(review.clone());
        state.error = ctx.input.job_err(SOL_SEND);
    }
}

#[fission_reducer(SolSubmitted)]
fn submitted(state: &mut AppState, ctx: &mut ReducerContext<AppState>) {
    if let Some(entry) = ctx.input.job_ok(SOL_SEND) {
        state
            .solana
            .entries
            .retain(|item| item.key() != entry.key());
        state.solana.entries.insert(0, entry);
        state.solana.reset_order();
        state.conversation.clear();
        state.stage = Stage::Draft;
        ctx.effects.navigate(tavern::Page::Chalkboard.path());
        refresh(state, RefreshSol, ctx);
    }
}

#[fission_reducer(RefreshSol)]
pub(super) fn refresh(state: &mut AppState, ctx: &mut ReducerContext<AppState>) {
    if state.solana.tracking {
        return;
    }
    let pending: Vec<_> = state
        .solana
        .entries
        .iter()
        .filter(|entry| !entry.status.terminal())
        .cloned()
        .collect();
    if !pending.is_empty() {
        state.solana.tracking = true;
        ctx.effects
            .app(SOL_TRACK, pending)
            .on_ok(Tracked.into())
            .on_err(LedgerFailed.into());
    }
}

#[fission_reducer(Tracked)]
fn tracked(state: &mut AppState, ctx: &mut ReducerContext<AppState>) {
    state.solana.tracking = false;
    if let Some((updates, error)) = ctx.input.job_ok(SOL_TRACK) {
        state.solana.tracking_error = error;
        for entry in updates {
            if let Some(current) = state
                .solana
                .entries
                .iter_mut()
                .find(|current| current.key() == entry.key())
            {
                let confirmed =
                    !current.status.terminal() && matches!(entry.status, Status::Confirmed(_));
                *current = entry;
                if confirmed {
                    state.solana.balance = Read::Idle;
                }
            }
        }
    }
    if !state.solana.waiting
        && state
            .solana
            .entries
            .iter()
            .any(|entry| !entry.status.terminal())
    {
        state.solana.waiting = true;
        ctx.effects
            .app(SOL_TICK, ())
            .on_ok(Ticked.into())
            .on_err(LedgerFailed.into());
    }
}

#[fission_reducer(Ticked)]
fn ticked(state: &mut AppState, ctx: &mut ReducerContext<AppState>) {
    state.solana.waiting = false;
    refresh(state, RefreshSol, ctx);
}

#[fission_reducer(LedgerFailed)]
fn ledger_failed(state: &mut AppState, ctx: &mut ReducerContext<AppState>) {
    state.solana.tracking = false;
    state.solana.waiting = false;
    state.solana.tracking_error = ctx
        .input
        .job_err(SOL_INIT)
        .or_else(|| ctx.input.job_err(SOL_TRACK))
        .or_else(|| ctx.input.job_err(SOL_TICK));
}
