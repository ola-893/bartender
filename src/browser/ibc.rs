use super::screen::{action, tr, TermLine};
use super::*;
use crate::ibc::{
    order_fields, Route, TrackRequest, Tracking, TransferRequest, TransferReview, TransferState,
};
use crate::intent::{human_units, INPUT_DECIMALS};
use serde::Deserialize;

const PREFIX: &str = "bartender.ibc.v1/";

#[derive(Clone, Debug, Deserialize, Serialize)]
pub(super) struct Entry {
    request: TrackRequest,
    tracking: Tracking,
}

impl Entry {
    fn key(&self) -> String {
        let review = &self.request.review;
        format!("{PREFIX}{}/{}", review.route.source_chain, review.memo)
    }
}

#[derive(Debug, Default)]
pub(super) struct Transfers {
    pub visible: bool,
    pub(super) route: Option<Route>,
    amount: String,
    recipient: String,
    signer: String,
    hash: String,
    review: Option<TransferReview>,
    busy: bool,
    needs_hash: bool,
    error: Option<String>,
    pub entries: Vec<Entry>,
    tracking: bool,
    waiting: bool,
    tracking_error: Option<String>,
}

job!(pub(super) InitIbc, INIT, (), (Option<Route>, Vec<Entry>));
job!(pub(super) ConnectIbc, IBC_WALLET, (), Account);
job!(pub(super) ReviewIbc, REVIEW, TransferRequest, TransferReview);
job!(pub(super) SignIbc, IBC_SIGN, TransferReview, Option<Entry>);
job!(pub(super) ExportIbc, IBC_EXPORT, TransferReview, ());
job!(pub(super) RecordIbc, RECORD, Entry, Entry);
job!(pub(super) TrackIbc, TRACK, Vec<Entry>, (Vec<Entry>, Option<String>));
job!(pub(super) TickIbc, TICK, (), ());

pub(super) fn start(ctx: &mut ReducerContext<AppState>) {
    ctx.effects
        .app(INIT, ())
        .on_ok(IbcReady.into())
        .on_err(IbcTrackFailed.into());
}

pub(super) async fn initialize() -> Result<(Option<Route>, Vec<Entry>), String> {
    let route = get("/api/ibc/route").await?;
    let storage = history::storage()?;
    let mut entries = Vec::new();
    for index in 0..storage
        .length()
        .map_err(|_| "Could not read saved transfers.")?
    {
        let key = storage
            .key(index)
            .map_err(|_| "Could not read transfer keys.")?;
        let Some(key) = key.filter(|key| key.starts_with(PREFIX)) else {
            continue;
        };
        if let Some(entry) = storage
            .get_item(&key)
            .map_err(|_| "Could not read a saved transfer.")?
            .and_then(|value| serde_json::from_str::<Entry>(&value).ok())
            .filter(|entry| entry.key() == key)
        {
            entries.push(entry);
        }
    }
    entries.sort_by_key(|entry| std::cmp::Reverse(entry.request.review.packet_timeout));
    Ok((route, entries))
}

fn save(entry: &Entry) -> Result<(), String> {
    let json =
        serde_json::to_string(entry).map_err(|_| "Could not encode the tracked transfer.")?;
    history::storage()?
        .set_item(&entry.key(), &json)
        .map_err(|_| "Could not save the transfer to the Chalkboard.".into())
}

pub(super) fn record(entry: Entry) -> Result<Entry, String> {
    save(&entry)?;
    Ok(entry)
}

pub(super) async fn sign(review: TransferReview) -> Result<Option<Entry>, String> {
    // Check storage before requesting a wallet broadcast, then persist its hash immediately.
    history::storage()?;
    let hash = wallet::sign_message(
        &review.signer,
        &review.route.source_chain,
        review.review_expires,
        review.wallet_message(),
    )
    .await
    .map_err(crate::workflow::SigningFailure::into_message)?;
    Ok(hash.map(|source_hash| {
        let entry = Entry {
            request: TrackRequest {
                review,
                source_hash,
            },
            tracking: Tracking::default(),
        };
        // The reducer will retain the hash even when storage becomes unavailable.
        let _ = save(&entry);
        entry
    }))
}

pub(super) fn export(review: TransferReview) -> Result<(), String> {
    if now() >= review.review_expires {
        return Err("This review expired. Review the transfer again.".into());
    }
    wallet::download(review.unsigned_amino(), &format!("{}.json", review.memo))
}

pub(super) async fn track(mut entries: Vec<Entry>) -> Result<(Vec<Entry>, Option<String>), String> {
    let mut error = None;
    for entry in &mut entries {
        match post::<Tracking>("/api/ibc/track", &entry.request).await {
            Ok(tracking) => {
                if tracking.error.is_some() {
                    error = tracking.error.clone();
                }
                entry.tracking = tracking;
                if let Err(reason) = save(entry) {
                    error = Some(reason);
                }
            }
            Err(reason) => error = Some(reason),
        }
    }
    Ok((entries, error))
}

pub(super) async fn pause() -> Result<(), String> {
    use wasm_bindgen_futures::JsFuture;
    let window = web_sys::window().ok_or("A browser window is required.")?;
    let timer = js_sys::Promise::new(&mut |resolve, reject| {
        if window
            .set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, 6000)
            .is_err()
        {
            let _ = reject.call0(&wasm_bindgen::JsValue::NULL);
        }
    });
    JsFuture::from(timer)
        .await
        .map_err(|_| "Could not schedule the next transfer check.")?;
    Ok(())
}

pub(super) fn open_from_order(state: &mut AppState) {
    let Some(route) = &state.ibc.route else {
        state.error = Some("No verified IBC testnet route is configured.".into());
        return;
    };
    let (amount, recipient) = order_fields(&state.text);
    state.ibc.signer = state
        .account
        .as_ref()
        .filter(|account| account.chain == route.source_chain)
        .map(|account| account.address.clone())
        .unwrap_or_default();
    state.ibc.amount = amount;
    state.ibc.recipient = recipient;
    state.ibc.visible = true;
    state.ibc.needs_hash = false;
    state.ibc.error = None;
    state.error = None;
}

pub(super) fn register_reducers(ctx: &fission::build::BuildCtxHandle<AppState>) {
    ctx.register::<IbcReady, _>(reduce!(ready));
    ctx.register::<IbcConnected, _>(reduce!(connected));
    ctx.register::<IbcReviewed, _>(reduce!(reviewed));
    ctx.register::<IbcSigned, _>(reduce!(signed));
    ctx.register::<IbcExported, _>(reduce!(exported));
    ctx.register::<IbcRecorded, _>(reduce!(recorded));
    ctx.register::<IbcFailed, _>(reduce!(failed));
    ctx.register::<IbcTrackFailed, _>(reduce!(track_failed));
    ctx.register::<IbcTracked, _>(reduce!(tracked));
    ctx.register::<IbcTick, _>(reduce!(tick));
}

#[fission_reducer(IbcReady)]
fn ready(state: &mut AppState, ctx: &mut ReducerContext<AppState>) {
    if let Some((route, entries)) = ctx.input.job_ok(INIT) {
        state.ibc.route = route;
        state.ibc.entries = entries;
        refresh(state, IbcRefresh, ctx);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum Field {
    Amount,
    Recipient,
    Signer,
    Hash,
}

#[fission_reducer(IbcEdit)]
fn edit(state: &mut AppState, field: Field, ctx: &mut ReducerContext<AppState>) {
    if state.ibc.busy {
        return;
    }
    if let Some(change) = ctx.input.text_change() {
        let value = change.new_text.clone();
        match field {
            Field::Amount => state.ibc.amount = value,
            Field::Recipient => state.ibc.recipient = value,
            Field::Signer => state.ibc.signer = value,
            Field::Hash => state.ibc.hash = value,
        }
    }
}

#[fission_reducer(IbcBack)]
fn back(state: &mut AppState) {
    if state.ibc.busy {
        return;
    }
    if state.ibc.review.take().is_none() {
        state.ibc.visible = false;
    }
    state.ibc.needs_hash = false;
    state.ibc.error = None;
}

#[fission_reducer(IbcConnect)]
fn connect(state: &mut AppState, ctx: &mut ReducerContext<AppState>) {
    if state.ibc.busy {
        return;
    }
    state.ibc.busy = true;
    state.ibc.error = None;
    ctx.effects
        .app(IBC_WALLET, ())
        .on_ok(IbcConnected.into())
        .on_err(IbcFailed.into());
}

#[fission_reducer(IbcConnected)]
fn connected(state: &mut AppState, ctx: &mut ReducerContext<AppState>) {
    state.ibc.busy = false;
    if let (Some(route), Some(account)) = (&state.ibc.route, ctx.input.job_ok(IBC_WALLET)) {
        if route.source_chain == account.chain {
            state.ibc.signer = account.address;
        } else {
            state.ibc.error = Some(format!(
                "Switch Adena to {} for this transfer.",
                route.source_chain
            ));
        }
    }
}

#[fission_reducer(IbcReview)]
fn review(state: &mut AppState, ctx: &mut ReducerContext<AppState>) {
    if state.ibc.busy {
        return;
    }
    state.ibc.error = None;
    state.ibc.busy = true;
    let transfer = TransferRequest {
        signer: state.ibc.signer.trim().into(),
        recipient: state.ibc.recipient.trim().into(),
        amount: state.ibc.amount.trim().into(),
    };
    ctx.effects
        .app(REVIEW, transfer)
        .on_ok(IbcReviewed.into())
        .on_err(IbcFailed.into());
}

#[fission_reducer(IbcReviewed)]
fn reviewed(state: &mut AppState, ctx: &mut ReducerContext<AppState>) {
    state.ibc.busy = false;
    state.ibc.review = ctx.input.job_ok(REVIEW);
}

#[fission_reducer(IbcSubmit)]
fn submit(state: &mut AppState, export: bool, ctx: &mut ReducerContext<AppState>) {
    if state.ibc.busy || state.ibc.needs_hash {
        return;
    }
    let Some(review) = state.ibc.review.clone() else {
        return;
    };
    state.ibc.error = None;
    state.ibc.busy = true;
    if export {
        ctx.effects
            .app(IBC_EXPORT, review)
            .on_ok(IbcExported.into())
            .on_err(IbcFailed.into());
    } else {
        ctx.effects
            .app(IBC_SIGN, review)
            .on_ok(IbcSigned.into())
            .on_err(IbcFailed.into());
    }
}

#[fission_reducer(IbcExported)]
fn exported(state: &mut AppState) {
    state.ibc.busy = false;
    state.ibc.needs_hash = true;
}

#[fission_reducer(IbcSigned)]
fn signed(state: &mut AppState, ctx: &mut ReducerContext<AppState>) {
    state.ibc.busy = false;
    if let Some(Some(entry)) = ctx.input.job_ok(IBC_SIGN) {
        state.ibc.hash = entry.request.source_hash;
        record_hash(state, IbcTrackHash, ctx);
    } else {
        state.ibc.needs_hash = true;
    }
}

#[fission_reducer(IbcTrackHash)]
fn record_hash(state: &mut AppState, ctx: &mut ReducerContext<AppState>) {
    if state.ibc.busy {
        return;
    }
    let Some(review) = state.ibc.review.clone() else {
        return;
    };
    let hash = state.ibc.hash.trim();
    let hash = hash.strip_prefix("0x").unwrap_or(hash);
    if !(hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit())
        || hash.len() == 44
            && hash
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'=')))
    {
        state.ibc.error = Some("Enter the Gno transaction hash from your wallet.".into());
        return;
    }
    state.ibc.needs_hash = true;
    state.ibc.busy = true;
    ctx.effects
        .app(
            RECORD,
            Entry {
                request: TrackRequest {
                    review,
                    source_hash: hash.into(),
                },
                tracking: Tracking::default(),
            },
        )
        .on_ok(IbcRecorded.into())
        .on_err(IbcFailed.into());
}

#[fission_reducer(IbcRecorded)]
fn recorded(state: &mut AppState, ctx: &mut ReducerContext<AppState>) {
    state.ibc.busy = false;
    let Some(entry) = ctx.input.job_ok(RECORD) else {
        return;
    };
    state
        .ibc
        .entries
        .retain(|current| current.key() != entry.key());
    state.ibc.entries.insert(0, entry);
    state.ibc.visible = false;
    state.ibc.review = None;
    state.ibc.hash.clear();
    state.ibc.needs_hash = false;
    state.text.clear();
    ctx.effects.navigate(tavern::Page::Chalkboard.path());
    refresh(state, IbcRefresh, ctx);
}

#[fission_reducer(IbcFailed)]
fn failed(state: &mut AppState, ctx: &mut ReducerContext<AppState>) {
    state.ibc.busy = false;
    state.ibc.error = ctx
        .input
        .job_err(REVIEW)
        .or_else(|| ctx.input.job_err(IBC_WALLET))
        .or_else(|| ctx.input.job_err(IBC_SIGN))
        .or_else(|| ctx.input.job_err(IBC_EXPORT))
        .or_else(|| ctx.input.job_err(RECORD));
}

#[fission_reducer(IbcRefresh)]
fn refresh(state: &mut AppState, ctx: &mut ReducerContext<AppState>) {
    if state.ibc.tracking {
        return;
    }
    let entries: Vec<_> = state
        .ibc
        .entries
        .iter()
        .filter(|entry| {
            !entry.tracking.state.terminal()
                && Some(&entry.request.review.route) == state.ibc.route.as_ref()
        })
        .cloned()
        .collect();
    if !entries.is_empty() {
        state.ibc.tracking = true;
        ctx.effects
            .app(TRACK, entries)
            .on_ok(IbcTracked.into())
            .on_err(IbcTrackFailed.into());
    }
}

#[fission_reducer(IbcTrackFailed)]
fn track_failed(state: &mut AppState, ctx: &mut ReducerContext<AppState>) {
    state.ibc.tracking = false;
    state.ibc.waiting = false;
    state.ibc.tracking_error = ctx
        .input
        .job_err(INIT)
        .or_else(|| ctx.input.job_err(TRACK))
        .or_else(|| ctx.input.job_err(TICK));
}

#[fission_reducer(IbcTracked)]
fn tracked(state: &mut AppState, ctx: &mut ReducerContext<AppState>) {
    state.ibc.tracking = false;
    if let Some((updates, error)) = ctx.input.job_ok(TRACK) {
        state.ibc.tracking_error = error;
        for update in updates {
            if let Some(entry) = state.ibc.entries.iter_mut().find(|entry| {
                entry.key() == update.key()
                    && entry.request.source_hash == update.request.source_hash
            }) {
                *entry = update;
            }
        }
    }
    if !state.ibc.waiting
        && state.ibc.entries.iter().any(|entry| {
            !entry.tracking.state.terminal()
                && Some(&entry.request.review.route) == state.ibc.route.as_ref()
        })
    {
        state.ibc.waiting = true;
        ctx.effects
            .app(TICK, ())
            .on_ok(IbcTick.into())
            .on_err(IbcTrackFailed.into());
    }
}

#[fission_reducer(IbcTick)]
fn tick(state: &mut AppState, ctx: &mut ReducerContext<AppState>) {
    state.ibc.waiting = false;
    refresh(state, IbcRefresh, ctx);
}

pub(super) struct TransferPanel;

impl From<TransferPanel> for Widget {
    fn from(_: TransferPanel) -> Widget {
        let (ctx, view) = fission::build::current::<AppState>();
        let state = &view.state().ibc;
        let theme = &view.env().theme.tokens;
        let mut children =
            widgets![Text::new(tr("ibc_title")).size(theme.typography.heading2_size)];
        if let Some(route) = &state.route {
            children.push(TermLine("ibc_source", route.source_chain.clone()).into());
            children.push(TermLine("ibc_destination", route.destination_chain.clone()).into());
        }
        if let Some(review) = &state.review {
            children.push(
                TermLine(
                    "ibc_amount",
                    format!("{} GNOT", human_units(review.amount, INPUT_DECIMALS)),
                )
                .into(),
            );
            children.push(TermLine("ibc_recipient", review.recipient.clone()).into());
            children.push(TermLine("ibc_signer", review.signer.clone()).into());
            children.push(
                TermLine(
                    "ibc_fee",
                    format!("{} GNOT", human_units(review.fee, INPUT_DECIMALS)),
                )
                .into(),
            );
            children.push(
                TermLine(
                    "ibc_storage",
                    format!(
                        "{} GNOT",
                        human_units(review.storage_deposit, INPUT_DECIMALS)
                    ),
                )
                .into(),
            );
            if state.needs_hash {
                children.push(TransferField(Field::Hash).into());
                children.push(action(
                    "ibc_track",
                    "bartender.ibc-track",
                    ctx.bind(IbcTrackHash, reduce!(record_hash)),
                    state.busy,
                    false,
                ));
            } else {
                children.push(action(
                    "ibc_sign",
                    "bartender.ibc-sign",
                    ctx.bind(IbcSubmit(false), reduce!(submit)),
                    state.busy,
                    false,
                ));
                children.push(action(
                    "ibc_export",
                    "bartender.ibc-export",
                    ctx.bind(IbcSubmit(true), reduce!(submit)),
                    state.busy,
                    true,
                ));
            }
        } else {
            children.extend(widgets![
                TransferField(Field::Amount),
                TransferField(Field::Recipient),
                TransferField(Field::Signer),
                action(
                    "ibc_connect",
                    "bartender.ibc-connect",
                    ctx.bind(IbcConnect, reduce!(connect)),
                    state.busy,
                    true
                ),
                action(
                    "ibc_review",
                    "bartender.ibc-review",
                    ctx.bind(IbcReview, reduce!(review)),
                    state.busy,
                    false
                ),
            ]);
        }
        if let Some(error) = &state.error {
            children.push(Text::new(error.clone()).color(theme.colors.warning).into());
        }
        if state.busy {
            children.push(Text::new(tr("checking")).into());
        }
        children.push(action(
            "ibc_back",
            "bartender.ibc-back",
            ctx.bind(IbcBack, reduce!(back)),
            state.busy,
            true,
        ));
        Container::new(Column {
            gap: Some(theme.spacing.s),
            children,
            ..Default::default()
        })
        .bg(theme.colors.surface)
        .border_radius(theme.radii.large)
        .padding_all(theme.spacing.m)
        .into()
    }
}

struct TransferField(Field);

impl From<TransferField> for Widget {
    fn from(field: TransferField) -> Widget {
        let (ctx, view) = fission::build::current::<AppState>();
        let state = &view.state().ibc;
        let (value, key, id) = match field.0 {
            Field::Amount => (&state.amount, "ibc_amount", "bartender.ibc-amount"),
            Field::Recipient => (&state.recipient, "ibc_recipient", "bartender.ibc-recipient"),
            Field::Signer => (&state.signer, "ibc_signer", "bartender.ibc-signer"),
            Field::Hash => (&state.hash, "ibc_source_hash", "bartender.ibc-hash"),
        };
        TextInput {
            id: Some(WidgetId::explicit(id)),
            semantics_identifier: Some(id.into()),
            value: value.clone(),
            label: Some(tr(key)),
            on_input: Some(ctx.bind(IbcEdit(field.0), reduce!(edit))),
            read_only: state.busy,
            ..Default::default()
        }
        .into()
    }
}

pub(super) fn chalkboard(state: &Transfers) -> Vec<Widget> {
    let (ctx, view) = fission::build::current::<AppState>();
    let theme = &view.env().theme.tokens;
    let mut rows: Vec<Widget> = state
        .entries
        .iter()
        .take(50)
        .cloned()
        .map(|entry| {
            Composite {
                id: Some(WidgetId::explicit(&entry.key())),
                child: TransferRow(entry).into(),
                ..Default::default()
            }
            .into()
        })
        .collect();
    if let Some(error) = &state.tracking_error {
        rows.push(Text::new(error.clone()).color(theme.colors.warning).into());
    }
    if state.entries.iter().any(|entry| {
        !entry.tracking.state.terminal()
            && Some(&entry.request.review.route) == state.route.as_ref()
    }) {
        rows.push(action(
            "ibc_refresh",
            "bartender.ibc-refresh",
            ctx.bind(IbcRefresh, reduce!(refresh)),
            state.tracking,
            true,
        ));
    }
    rows
}

struct TransferRow(Entry);

impl From<TransferRow> for Widget {
    fn from(row: TransferRow) -> Widget {
        let (_, view) = fission::build::current::<AppState>();
        let theme = &view.env().theme.tokens;
        let entry = row.0;
        let review = &entry.request.review;
        let state = &entry.tracking.state;
        let status = match state {
            TransferState::Submitted => "ibc_submitted",
            TransferState::SourceFailed => "ibc_source_failed",
            TransferState::InFlight => "ibc_in_flight",
            TransferState::AwaitingRefund => "ibc_awaiting_refund",
            TransferState::Arrived { .. } => "ibc_arrived",
            TransferState::Refunded { timeout: true, .. } => "ibc_timed_out",
            TransferState::Refunded { timeout: false, .. } => "ibc_refunded",
        };
        let mut children = widgets![
            Text::new(tr(status))
                .color(theme.colors.heading)
                .weight(600),
            Text::new(format!(
                "{} GNOT · {} → {}",
                human_units(review.amount, INPUT_DECIMALS),
                review.route.source_chain,
                review.route.destination_chain
            )),
            TermLine("ibc_recipient", review.recipient.clone()),
            TermLine("ibc_source_hash", entry.request.source_hash),
        ];
        if let Some(packet) = entry.tracking.packet {
            children.push(
                TermLine(
                    "ibc_packet",
                    format!(
                        "{} → {} / #{}",
                        review.route.source_client,
                        review.route.destination_client,
                        packet.sequence
                    ),
                )
                .into(),
            );
        }
        match state {
            TransferState::Arrived {
                destination_hash,
                voucher,
            } => {
                children.push(TermLine("ibc_destination_hash", destination_hash.clone()).into());
                children.push(TermLine("ibc_voucher", voucher.clone()).into());
            }
            TransferState::Refunded {
                source_settlement_hash,
                ..
            } => {
                children.push(TermLine("ibc_refund_hash", source_settlement_hash.clone()).into());
            }
            _ => {}
        }
        Container::new(Column {
            gap: Some(theme.spacing.xs),
            children,
            ..Default::default()
        })
        .bg(theme.colors.surface)
        .border_radius(theme.radii.medium)
        .padding_all(theme.spacing.m)
        .into()
    }
}
