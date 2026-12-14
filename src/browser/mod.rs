mod activity;
mod cellar;
mod conversation;
mod history;
mod landing_art;
mod model_picker;
mod phantom;
mod prompts;
mod remainder;
mod screen;
mod shell;
mod solana_ui;
mod tavern;
mod wallet;

use fission::i18n::{Locale, TranslationBundle};
use fission::prelude::*;
use fission::theme::DesignMode;
use gloo_net::http::Request;
use serde::{de::DeserializeOwned, Serialize};
use std::collections::HashMap;

use crate::intent::{
    ConfirmRequest, InterpretRequest, KegQuote, Market, QuoteRequest, Receipt, Review, Terms,
    WalletBalances,
};
use crate::models::{InferenceRequest, ModelCatalog, ModelSelection};
use crate::remainder::{
    asks_about_remainder, Disposition, RemainderRequest, RemainderResult, StakeOnlyRequest,
};
use crate::workflow::{SigningFailure, Stage};
use conversation::OrderTurn;
use shell::BartenderScreen;
use tavern::{LedgerFilter, Read};
use wallet::Account;

include!(concat!(env!("OUT_DIR"), "/design.rs"));

#[derive(Debug, Default)]
pub struct AppState {
    market: Option<Market>,
    solana: solana::SolanaState,
    models: Option<ModelCatalog>,
    model: Option<ModelSelection>,
    model_menu_open: bool,
    loading_models: bool,
    model_list_error: bool,
    account: Option<Account>,
    cli_address: String,
    cli_mode: bool,
    exported: bool,
    text: String,
    conversation: Vec<OrderTurn>,
    pending_quote: Option<QuoteRequest>,
    selected_input: Option<u64>,
    paused_review: Option<Stage>,
    quote_after_connect: bool,
    remainder_requested: bool,
    stake_after_connect: Option<StakeOnlyRequest>,
    stage: Stage,
    error: Option<String>,
    connecting: bool,
    checking: bool,
    history: Vec<history::Entry>,
    ibc: ibc::Transfers,
    history_error: Option<String>,
    filter: LedgerFilter,
    expanded_receipt: Option<String>,
    keg: Read<KegQuote>,
    balances: Read<WalletBalances>,
    balance_address: Option<String>,
    balance_request: u64,
}

impl GlobalState for AppState {}

macro_rules! job {
    ($vis:vis $job:ident, $ref:ident, $req:ty, $ok:ty) => {
        job!($vis $job, $ref, $req, $ok, String);
    };
    ($vis:vis $job:ident, $ref:ident, $req:ty, $ok:ty, $err:ty) => {
        $vis struct $job;
        impl fission::core::JobSpec for $job {
            type Request = $req;
            type Ok = $ok;
            type Err = $err;
            const NAME: &'static str = stringify!($job);
        }
        $vis const $ref: fission::core::JobRef<$job> = fission::core::JobRef::new(stringify!($job));
    };
}

job!(LoadMarket, MARKET, (), Market);
job!(LoadModels, MODELS, (), ModelCatalog);
job!(ConnectWallet, WALLET, (), Account);
job!(InterpretDraft, INTERPRET, InferenceRequest, QuoteRequest);
job!(QuoteSwap, QUOTE, QuoteRequest, Review);
job!(FindRemainder, REMAINDER, RemainderRequest, RemainderResult);
job!(QuoteStakeOnly, STAKE_ONLY, StakeOnlyRequest, Review);
job!(
    RequestSignature,
    SIGN,
    Terms,
    Option<String>,
    SigningFailure
);
job!(ReadConfirmation, CONFIRM, ConfirmRequest, Option<Receipt>);
job!(ExportTransaction, EXPORT, Review, ());
job!(LoadHistory, LOAD_HISTORY, (), Vec<history::Entry>);
job!(SaveHistory, SAVE_HISTORY, history::Entry, ());
job!(InspectKeg, KEG, (), KegQuote);
job!(
    ReadBalances,
    BALANCES,
    (u64, String),
    (u64, String, Result<WalletBalances, String>)
);
mod exploration;
mod ibc;

mod solana;

#[fission_reducer(Started)]
fn started(state: &mut AppState, ctx: &mut ReducerContext<AppState>) {
    ctx.effects
        .app(MARKET, ())
        .on_ok(MarketLoaded.into())
        .on_err(MarketFailed.into());
    model_picker::load_models(state, ctx);
    solana::startup(ctx);
    ibc::start(ctx);
    ctx.effects
        .app(LOAD_HISTORY, ())
        .on_ok(tavern::HistoryLoaded.into())
        .on_err(tavern::HistoryFailed.into());
}

#[fission_reducer(MarketLoaded)]
fn market_loaded(state: &mut AppState, ctx: &mut ReducerContext<AppState>) {
    state.market = ctx.input.job_ok(MARKET);
}

#[fission_reducer(MarketFailed)]
fn market_failed(state: &mut AppState, ctx: &mut ReducerContext<AppState>) {
    state.error = ctx.input.job_err(MARKET);
}

#[fission_reducer(Connect)]
fn connect(state: &mut AppState, ctx: &mut ReducerContext<AppState>) {
    if state.connecting || !matches!(state.stage, Stage::Draft) {
        return;
    }
    state.connecting = true;
    state.error = None;
    ctx.effects
        .app(WALLET, ())
        .on_ok(WalletConnected.into())
        .on_err(WalletFailed.into());
}

#[fission_reducer(SelectCli)]
fn select_cli(state: &mut AppState) {
    if matches!(state.stage, Stage::Draft) && !state.connecting {
        state.account = None;
        state.cli_mode = !state.cli_mode;
        state.error = None;
    }
}

#[fission_reducer(EditSigner)]
fn edit_signer(state: &mut AppState, ctx: &mut ReducerContext<AppState>) {
    if matches!(state.stage, Stage::Draft) && state.cli_mode {
        if let Some(change) = ctx.input.text_change() {
            state.cli_address = change.new_text.clone();
        }
    }
}

#[fission_reducer(WalletConnected)]
fn wallet_connected(state: &mut AppState, ctx: &mut ReducerContext<AppState>) {
    state.connecting = false;
    let Some(account) = ctx.input.job_ok(WALLET) else {
        return;
    };
    if let Some(market) = &state.market {
        if account.chain != market.chain {
            state.account = None;
            state.error = Some(format!(
                "Switch Adena to {}, then connect again.",
                market.chain
            ));
            return;
        }
    }
    state.account = Some(account);
    tavern::load_balances(state, ctx);
    if let Some(request) = state.stake_after_connect.take() {
        remainder::prepare_stake(state, ctx, request);
        return;
    }
    if std::mem::take(&mut state.quote_after_connect) {
        ctx.effects.navigate(tavern::Page::Order.path());
        quote_order(state, ctx);
    }
}

#[fission_reducer(WalletFailed)]
fn wallet_failed(state: &mut AppState, ctx: &mut ReducerContext<AppState>) {
    state.connecting = false;
    state.error = ctx.input.job_err(WALLET);
}

// Adapted from Worka's UpdateHomePrompt reducer (see NOTICE).
#[fission_reducer(EditIntent)]
fn edit_intent(state: &mut AppState, ctx: &mut ReducerContext<AppState>) {
    if state.stage.accepts_message() {
        if let Some(change) = ctx.input.text_change() {
            state.text = change.new_text.clone();
        }
    }
}

#[fission_reducer(Prepare)]
fn prepare(state: &mut AppState, ctx: &mut ReducerContext<AppState>) {
    if !state.stage.accepts_message() || state.connecting || state.solana.connecting {
        return;
    }
    use crate::questions::{route, MessageRoute, OrderLane};

    if state.text.trim().is_empty() {
        if !matches!(state.stage, Stage::Draft) {
            return;
        }
        if state.solana.in_conversation {
            solana::prepare_order(state, ctx);
        } else if state.pending_quote.is_some() {
            quote_order(state, ctx);
        }
        return;
    }
    if state.stage.is_review() {
        state.paused_review = Some(std::mem::take(&mut state.stage));
    }

    if let Some(movement) = crate::dialogue::conversational_move(&state.text) {
        handle_conversation_move(state, ctx, movement);
        return;
    }
    if correct_gno_terms(state, ctx) {
        return;
    }

    let is_remainder = state.market.as_ref().is_some_and(|market| {
        market.chain == crate::intent::ONYX && asks_about_remainder(&state.text)
    });
    if is_remainder {
        state.remainder_requested = true;
        let question = state.text.trim().to_ascii_lowercase();
        if question.starts_with("what ") || question == "remainder options" {
            state.text.clear();
            if state.pending_quote.is_some() {
                quote_order(state, ctx);
            } else {
                state.error =
                    Some("Complete a swap-and-send order to see options for what’s left.".into());
            }
            return;
        }
        draft_gno(state, ctx, false);
        return;
    }

    let last_order = state
        .conversation
        .iter()
        .rfind(|turn| turn.evidence.is_some());
    let lane = if state.solana.in_conversation {
        Some(OrderLane::Solana)
    } else {
        last_order.map(|_| OrderLane::Gno)
    };
    let pending = last_order.is_some_and(|turn| {
        turn.response
            .as_ref()
            .is_some_and(|problem| problem.field.is_some())
            || matches!(
                turn.solana_question,
                Some(crate::solana::Clarify::Amount | crate::solana::Clarify::Recipient)
            )
    });
    if lane.is_none() && state.paused_review.is_none() && exploration::continue_practice(state, ctx)
    {
        return;
    }
    match route(&state.text, lane, pending) {
        MessageRoute::Explore(topic) => exploration::ask(state, topic, ctx),
        MessageRoute::ChooseQuote => {
            exploration::use_quote(state, crate::dialogue::Adjustment::Keep, ctx)
        }
        MessageRoute::Draft(OrderLane::Ibc) | MessageRoute::Clarify(OrderLane::Ibc) => {
            ibc::open_from_order(state)
        }
        MessageRoute::Draft(OrderLane::Solana) | MessageRoute::Clarify(OrderLane::Solana) => {
            if lane != Some(OrderLane::Solana) {
                retire_order(state);
            }
            solana::prepare_order(state, ctx);
        }
        route => {
            if lane == Some(OrderLane::Solana) {
                retire_order(state);
            }
            draft_gno(
                state,
                ctx,
                matches!(route, MessageRoute::Clarify(OrderLane::Gno)),
            );
        }
    }
}

fn retire_order(state: &mut AppState) {
    for turn in &mut state.conversation {
        turn.evidence = None;
    }
    state.solana.reset_order();
    state.pending_quote = None;
    state.paused_review = None;
    state.selected_input = None;
    state.quote_after_connect = false;
    state.remainder_requested = false;
    state.stake_after_connect = None;
}

fn correct_gno_terms(state: &mut AppState, ctx: &mut ReducerContext<AppState>) -> bool {
    let Some(market) = &state.market else {
        return false;
    };
    let Some(correction) =
        crate::dialogue::correction(&state.text, &market.symbol, market.decimals)
    else {
        return false;
    };
    apply_gno_correction(state, ctx, correction)
}

fn apply_gno_correction(
    state: &mut AppState,
    ctx: &mut ReducerContext<AppState>,
    correction: crate::dialogue::Correction,
) -> bool {
    use crate::dialogue::Correction;
    use crate::intent::human_units;
    let (Some(market), Some(mut order)) = (&state.market, state.pending_quote.clone()) else {
        return false;
    };
    let evidence = match correction {
        Correction::Minimum(amount) => {
            let amount = human_units(amount, market.decimals);
            order.draft.minimum_output = Some(amount.clone());
            format!("Minimum output: {amount} {}.", market.symbol)
        }
        Correction::Split(bps) => {
            let split = human_units(bps, 2);
            order.draft.split_percent = Some(split.clone());
            format!("Send {split}% of the actual output to the recipient.")
        }
        Correction::Recipient(address) => {
            order.draft.recipient = Some(address.clone());
            format!("Recipient: {address}")
        }
    };
    let text = format!("{}\n{evidence}", order.request.text);
    if text.len() > 4096 || order.draft.check(&text, market).is_err() {
        return false;
    }
    order.request.text = text;
    state.pending_quote = Some(order);
    state.paused_review = None;
    conversation::note_with_evidence(state, ctx, "chat_terms_updated", Some(evidence));
    true
}

fn handle_conversation_move(
    state: &mut AppState,
    ctx: &mut ReducerContext<AppState>,
    movement: crate::dialogue::Move,
) {
    use crate::dialogue::{Adjustment, Move};
    match movement {
        Move::UseQuote(adjustment) => exploration::use_quote(state, adjustment, ctx),
        Move::ComparedAmount(larger) => exploration::use_comparison(state, larger, ctx),
        Move::AdjustAmount(_) | Move::HalveInput => {
            let adjustment = match movement {
                Move::AdjustAmount(adjustment) => adjustment,
                _ => Adjustment::Half,
            };
            let pending_amount = state
                .pending_quote
                .as_ref()
                .and_then(|order| order.draft.input_amount.as_deref())
                .and_then(|amount| {
                    crate::intent::units(amount, crate::intent::INPUT_DECIMALS).ok()
                });
            if state.solana.in_conversation {
                conversation::note(state, ctx, "chat_sol_amount");
            } else if movement == Move::AdjustAmount(Adjustment::Half)
                && state.pending_quote.is_some()
            {
                conversation::note(state, ctx, "chat_half_which");
            } else if let Some(input) = state
                .selected_input
                .or(pending_amount)
                .or_else(|| exploration::latest_swap(state))
                .and_then(|amount| adjustment.resolve(amount))
            {
                exploration::refresh_selected_swap(state, input, ctx);
            } else {
                conversation::note(state, ctx, "chat_input_amount");
            }
        }
        Move::SameRecipient => {
            let signer = if state.solana.in_conversation {
                state.solana.account.clone()
            } else {
                tavern::signer(state)
            };
            let mut addresses: Vec<_> = state
                .conversation
                .iter()
                .filter(|turn| turn.order_turn)
                .flat_map(|turn| turn.message.split(|ch: char| !ch.is_ascii_alphanumeric()))
                .filter(|address| signer.as_deref() != Some(*address))
                .filter(|address| {
                    if state.solana.in_conversation {
                        crate::solana::address(address).is_ok()
                    } else {
                        crate::intent::valid_address(address)
                    }
                })
                .map(str::to_owned)
                .collect();
            addresses.sort();
            addresses.dedup();
            match addresses.as_slice() {
                [address] if state.solana.in_conversation => {
                    state.paused_review = None;
                    solana::prepare_with_evidence(state, ctx, Some(address.clone()));
                }
                [address] => {
                    if !apply_gno_correction(
                        state,
                        ctx,
                        crate::dialogue::Correction::Recipient(address.clone()),
                    ) {
                        draft_gno_with_evidence(
                            state,
                            ctx,
                            false,
                            Some(format!("Recipient: {address}")),
                        );
                    }
                }
                [] => conversation::note(state, ctx, "chat_recipient_needed"),
                _ => conversation::note(state, ctx, "chat_recipient_ambiguous"),
            }
        }
        Move::Review => {
            if let Some(review) = state.paused_review.take() {
                let message = std::mem::take(&mut state.text);
                state.conversation.push(OrderTurn::resolved(message, None));
                state.stage = review;
                conversation::show_review(ctx);
            } else if state.solana.in_conversation {
                if state.solana.draft.is_some() {
                    let message = std::mem::take(&mut state.text);
                    state.conversation.push(OrderTurn::resolved(message, None));
                    if state.solana.account.is_some() {
                        solana::prepare_order(state, ctx);
                    } else {
                        conversation::show_latest(ctx);
                    }
                } else {
                    let key = state
                        .conversation
                        .iter()
                        .rfind(|turn| turn.evidence.is_some())
                        .and_then(|turn| turn.solana_question)
                        .map_or("chat_review_needed", conversation::solana_question_key);
                    conversation::note(state, ctx, key);
                }
            } else if state.pending_quote.is_some() {
                let message = std::mem::take(&mut state.text);
                state.conversation.push(OrderTurn::resolved(message, None));
                if tavern::signer(state).is_some() {
                    quote_order(state, ctx);
                } else {
                    conversation::show_latest(ctx);
                }
            } else if state
                .conversation
                .iter()
                .any(|turn| turn.evidence.is_some())
            {
                draft_gno_with_evidence(state, ctx, false, Some(String::new()));
            } else {
                conversation::note(state, ctx, "chat_review_needed");
            }
        }
    }
}

fn draft_gno(state: &mut AppState, ctx: &mut ReducerContext<AppState>, clarification: bool) {
    draft_gno_with_evidence(state, ctx, clarification, None);
}

fn draft_gno_with_evidence(
    state: &mut AppState,
    ctx: &mut ReducerContext<AppState>,
    clarification: bool,
    evidence: Option<String>,
) {
    let Some(market) = &state.market else { return };
    let previous = clarification
        .then(|| {
            state
                .conversation
                .iter()
                .rfind(|turn| turn.evidence.is_some())
        })
        .flatten();
    let message = state.text.trim().to_owned();
    let turn = match evidence {
        Some(evidence) => OrderTurn::resolved(message, Some(evidence)),
        None => OrderTurn::new(message, previous, market),
    };
    let text = state
        .conversation
        .iter()
        .chain(std::iter::once(&turn))
        .filter_map(|entry| entry.evidence.as_deref())
        .collect::<Vec<_>>()
        .join("\n");
    if text.len() > 4096 {
        state.error =
            Some("This order is too long. Start a new order with the current details.".into());
        return;
    }
    state.conversation.push(turn);
    state.pending_quote = None;
    state.paused_review = None;
    state.text.clear();
    state.stage = Stage::Interpreting;
    state.error = None;
    conversation::show_latest(ctx);
    state.model_menu_open = false;
    let request = InferenceRequest {
        order: InterpretRequest {
            text,
            signer: String::new(),
        },
        model: state.model.clone(),
    };
    ctx.effects
        .app(INTERPRET, request)
        .on_ok(Interpreted.into())
        .on_err(InterpretFailed.into());
}

#[fission_reducer(ConnectForQuote)]
fn connect_for_quote(state: &mut AppState, ctx: &mut ReducerContext<AppState>) {
    state.quote_after_connect = true;
    ctx.effects.navigate(tavern::Page::Cellar.path());
}

#[fission_reducer(Interpreted)]
fn interpreted(state: &mut AppState, ctx: &mut ReducerContext<AppState>) {
    let (Stage::Interpreting, Some(market), Some(mut input)) =
        (&state.stage, &state.market, ctx.input.job_ok(INTERPRET))
    else {
        return;
    };
    state.stage = Stage::Draft;
    if let Some(input_amount) = state.selected_input {
        input.draft.input_token.get_or_insert_with(|| "GNOT".into());
        input
            .draft
            .output_token
            .get_or_insert_with(|| market.symbol.clone());
        input.draft.input_amount = Some(crate::intent::human_units(
            input_amount,
            crate::intent::INPUT_DECIMALS,
        ));
    }
    if let Err(problem) = input.draft.check(&input.request.text, market) {
        if let Some(turn) = state.conversation.last_mut() {
            turn.response = Some(problem);
        }
        conversation::show_latest(ctx);
        return;
    }
    state.pending_quote = Some(input);
    if tavern::signer(state).is_some() {
        quote_order(state, ctx);
    } else {
        conversation::show_latest(ctx);
    }
}

fn quote_order(state: &mut AppState, ctx: &mut ReducerContext<AppState>) {
    let (Some(mut order), Some(signer)) = (state.pending_quote.clone(), tavern::signer(state))
    else {
        return;
    };
    if order.draft.recipient.as_deref() == Some(signer.as_str()) {
        state.pending_quote = None;
        if let Some(turn) = state.conversation.last_mut() {
            turn.response = Some(crate::intent::OrderProblem {
                field: Some(crate::intent::OrderField::Recipient),
                message: "The recipient must be different from the signer.".into(),
            });
        }
        return;
    }
    order.request.signer = signer;
    state.paused_review = None;
    if state.remainder_requested {
        remainder::request_options(state, ctx, order, None, None);
        return;
    }
    state.stage = Stage::Quoting;
    state.error = None;
    ctx.effects
        .app(QUOTE, order)
        .on_ok(Quoted.into())
        .on_err(QuoteFailed.into());
}

#[fission_reducer(InterpretFailed)]
fn interpret_failed(state: &mut AppState, ctx: &mut ReducerContext<AppState>) {
    if matches!(state.stage, Stage::Interpreting) {
        state.stage = Stage::Draft;
        if let Some(turn) = state.conversation.pop() {
            state.text = turn.message;
        }
        state.error = ctx.input.job_err(INTERPRET);
    }
}

#[fission_reducer(Quoted)]
fn quoted(state: &mut AppState, ctx: &mut ReducerContext<AppState>) {
    if let (Stage::Quoting, Some(review)) = (&state.stage, ctx.input.job_ok(QUOTE)) {
        state.stage = Stage::Reviewing(review);
        conversation::show_review(ctx);
    }
}

#[fission_reducer(QuoteFailed)]
fn quote_failed(state: &mut AppState, ctx: &mut ReducerContext<AppState>) {
    if matches!(state.stage, Stage::Quoting) {
        state.stage = Stage::Draft;
        state.error = ctx.input.job_err(QUOTE);
    }
}

#[fission_reducer(Edit)]
fn edit(state: &mut AppState) {
    if matches!(
        state.stage,
        Stage::Reviewing(_) | Stage::Choosing(_) | Stage::Confirmed { .. }
    ) || matches!(&state.stage, Stage::Confirming { review, .. } if now() >= review.terms.expires_at + 60)
    {
        if !matches!(&state.stage, Stage::Reviewing(review) if review.terms.stake_origin.is_none())
            && !matches!(state.stage, Stage::Choosing(_))
        {
            state.conversation.clear();
            state.pending_quote = None;
            state.selected_input = None;
            state.text.clear();
            state.remainder_requested = false;
        }
        state.stage = Stage::Draft;
        state.error = None;
        state.checking = false;
        state.exported = false;
    }
}

#[fission_reducer(NewConversation)]
fn new_conversation(state: &mut AppState) {
    if state.stage.accepts_message() {
        state.stage = Stage::Draft;
        state.solana.reset_order();
        state.conversation.clear();
        state.pending_quote = None;
        state.selected_input = None;
        state.paused_review = None;
        state.quote_after_connect = false;
        state.remainder_requested = false;
        state.stake_after_connect = None;
        state.text.clear();
        state.error = None;
    }
}

#[fission_reducer(Sign)]
fn sign(state: &mut AppState, ctx: &mut ReducerContext<AppState>) {
    if state.cli_mode
        && matches!(&state.stage, Stage::Reviewing(review) if review.terms.stake.is_some())
    {
        state.error = Some("Connect Adena to sign and confirm a staking plan.".into());
        return;
    }
    match state.stage.begin_signing(now()) {
        Ok(review) => {
            state.error = None;
            if state.cli_mode {
                ctx.effects
                    .app(EXPORT, review)
                    .on_ok(Exported.into())
                    .on_err(ExportFailed.into());
            } else {
                ctx.effects
                    .app(SIGN, review.terms)
                    .on_ok(WalletSubmitted.into())
                    .on_err(SignatureFailed.into());
            }
        }
        Err(error) => state.error = Some(error.into()),
    }
}

#[fission_reducer(Exported)]
fn exported(state: &mut AppState) {
    if let Stage::Signing(review) = &state.stage {
        state.stage = Stage::Confirming {
            review: review.clone(),
            hash: None,
        };
        state.exported = true;
    }
}

#[fission_reducer(ExportFailed)]
fn export_failed(state: &mut AppState, ctx: &mut ReducerContext<AppState>) {
    if let Stage::Signing(review) = &state.stage {
        state.stage = Stage::Reviewing(review.clone());
        state.error = ctx.input.job_err(EXPORT);
    }
}

#[fission_reducer(WalletSubmitted)]
fn wallet_submitted(state: &mut AppState, ctx: &mut ReducerContext<AppState>) {
    if let (Stage::Signing(review), Some(hash)) = (&state.stage, ctx.input.job_ok(SIGN)) {
        state.stage = Stage::Confirming {
            review: review.clone(),
            hash,
        };
        begin_confirmation(state, ctx);
    }
}

#[fission_reducer(SignatureFailed)]
fn signature_failed(state: &mut AppState, ctx: &mut ReducerContext<AppState>) {
    let failure = ctx.input.job_err(SIGN).unwrap_or_else(|| {
        SigningFailure::SubmissionUnknown(
            "Could not determine whether Adena submitted the transaction.".into(),
        )
    });
    if let Some(message) = state.stage.signing_failed(failure) {
        state.error = Some(message);
    }
}

fn begin_confirmation(state: &mut AppState, ctx: &mut ReducerContext<AppState>) {
    if let Stage::Confirming { review, hash } = &state.stage {
        if state.checking {
            return;
        }
        state.checking = true;
        ctx.effects
            .app(
                CONFIRM,
                ConfirmRequest {
                    terms: review.terms.clone(),
                    hash: hash.clone(),
                },
            )
            .on_ok(ReceiptChecked.into())
            .on_err(ConfirmationFailed.into());
    }
}

#[fission_reducer(Check)]
fn check(state: &mut AppState, ctx: &mut ReducerContext<AppState>) {
    begin_confirmation(state, ctx);
}

#[fission_reducer(ReceiptChecked)]
fn receipt_checked(state: &mut AppState, ctx: &mut ReducerContext<AppState>) {
    state.checking = false;
    if let (Stage::Confirming { review, hash }, Some(result)) =
        (&state.stage, ctx.input.job_ok(CONFIRM))
    {
        if let Some(receipt) = result {
            let entry = history::Entry {
                terms: review.terms.clone(),
                receipt: receipt.clone(),
                observed_at: now(),
                hash: hash.clone(),
            };
            if !state
                .history
                .iter()
                .any(|current| current.key() == entry.key())
            {
                state.history.push(entry.clone());
                history::sort(&mut state.history);
                ctx.effects
                    .app(SAVE_HISTORY, entry)
                    .on_err(tavern::HistorySaveFailed.into());
            }
            state.balances = Read::Idle;
            state.balance_address = None;
            state.stage = Stage::Confirmed {
                receipt,
                hash: hash.clone(),
                terms: review.terms.clone(),
            };
            state.error = None;
        } else {
            state.error = Some(
                "No confirmed settlement yet. Check the wallet activity and check again.".into(),
            );
        }
    }
}

#[fission_reducer(ConfirmationFailed)]
fn confirmation_failed(state: &mut AppState, ctx: &mut ReducerContext<AppState>) {
    state.checking = false;
    state.error = ctx.input.job_err(CONFIRM);
}

fn environment() -> Env {
    let mut env = Env::default();
    for (locale, file) in [
        ("en-US", include_str!("../../i18n/en-US.json")),
        ("es-ES", include_str!("../../i18n/es-ES.json")),
    ] {
        let messages: HashMap<String, String> =
            serde_json::from_str(file).expect("valid checked-in translations");
        env.i18n.add_bundle(TranslationBundle {
            locale: Locale::from(locale),
            messages,
        });
    }
    env.locale = Locale::from("en-US");
    env
}

async fn decode<T: DeserializeOwned>(response: gloo_net::http::Response) -> Result<T, String> {
    if !response.ok() {
        let status = response.status();
        return Err(response
            .json::<serde_json::Value>()
            .await
            .ok()
            .and_then(|value| value.get("error")?.as_str().map(str::to_owned))
            .unwrap_or_else(|| {
                format!("Bartender returned HTTP {status}. Check the local server.")
            }));
    }
    response
        .json()
        .await
        .map_err(|_| "Bartender returned invalid data.".into())
}

async fn get<T: DeserializeOwned>(path: &str) -> Result<T, String> {
    let response = Request::get(path)
        .send()
        .await
        .map_err(|_| "Cannot reach the local Bartender server.")?;
    decode(response).await
}

async fn post<T: DeserializeOwned>(path: &str, payload: &impl Serialize) -> Result<T, String> {
    let request = Request::post(path)
        .json(payload)
        .map_err(|error| error.to_string())?;
    let response = request
        .send()
        .await
        .map_err(|_| "Cannot reach the local Bartender server.")?;
    decode(response).await
}

pub fn now() -> u64 {
    (js_sys::Date::now() / 1000.0) as u64
}

#[wasm_bindgen::prelude::wasm_bindgen(start)]
pub fn run() -> Result<(), wasm_bindgen::JsValue> {
    console_error_panic_hook::set_once();
    phantom::discover()?;
    let environment = environment();
    WebApp::<AppState, _>::new(BartenderScreen)
        .with_design_system::<BartenderDesign>(DesignMode::Dark)
        .with_sync_env(move |_, env| {
            env.i18n = environment.i18n.clone();
            env.locale = environment.locale.clone();
        })
        .with_title("Bartender")
        .with_mount_selector("#fission-web-mount")
        .with_startup_action(Started)
        .with_async(|jobs| {
            jobs.register_job(MODELS, |(), _| async { get("/api/models").await });
            jobs.register_job(MARKET, |(), _| async {
                let response = Request::get("/api/market")
                    .send()
                    .await
                    .map_err(|_| "Start the local Bartender server.")?;
                decode(response).await
            });
            jobs.register_job(LOAD_HISTORY, |(), _| async { history::load() });
            jobs.register_job(
                SAVE_HISTORY,
                |entry, _| async move { history::save(&entry) },
            );
            jobs.register_job(KEG, |(), _| async { get("/api/keg").await });
            jobs.register_job(exploration::EXPLORE, |request, _| async move {
                post("/api/explore", &request).await
            });
            jobs.register_job(BALANCES, |(request, address), _| async move {
                let result = get(&format!("/api/cellar?address={address}")).await;
                Ok((request, address, result))
            });
            jobs.register_job(WALLET, |(), _| wallet::connect());
            jobs.register_job(INTERPRET, |request, _| async move {
                post("/api/interpret", &request).await
            });
            jobs.register_job(QUOTE, |request, _| async move {
                post("/api/quote", &request).await
            });
            jobs.register_job(REMAINDER, |request, _| async move {
                post("/api/remainder", &request).await
            });
            jobs.register_job(STAKE_ONLY, |request, _| async move {
                post("/api/stake-only", &request).await
            });
            jobs.register_job(SIGN, |terms, _| wallet::sign(terms));
            jobs.register_job(EXPORT, |review, _| async move { wallet::export(review) });
            jobs.register_job(CONFIRM, |request, _| async move {
                post("/api/confirm", &request).await
            });
            jobs.register_job(solana::SOL_INIT, |(), _| solana::load());
            jobs.register_job(solana::SOL_CONNECT, |silent, _| phantom::connect(silent));
            jobs.register_job(solana::SOL_DRAFT, |request, _| async move {
                post("/api/solana/interpret", &request).await
            });
            jobs.register_job(solana::SOL_REVIEW, |request, _| async move {
                post("/api/solana/review", &request).await
            });
            jobs.register_job(solana::SOL_SEND, |review, _| {
                solana::sign_and_submit(review)
            });
            jobs.register_job(solana::SOL_TRACK, |records, _| solana::track(records));
            jobs.register_job(solana::SOL_TICK, |(), _| solana::delay());
            jobs.register_job(solana::SOL_BALANCE, |owner, _| solana::read_balance(owner));
            jobs.register_job(ibc::INIT, |(), _| ibc::initialize());
            jobs.register_job(ibc::IBC_WALLET, |(), _| wallet::connect());
            jobs.register_job(ibc::REVIEW, |request, _| async move {
                post("/api/ibc/review", &request).await
            });
            jobs.register_job(ibc::IBC_SIGN, |review, _| ibc::sign(review));
            jobs.register_job(
                ibc::IBC_EXPORT,
                |review, _| async move { ibc::export(review) },
            );
            jobs.register_job(ibc::RECORD, |entry, _| async move { ibc::record(entry) });
            jobs.register_job(ibc::TRACK, |input, _| ibc::track(input));
            jobs.register_job(ibc::TICK, |(), _| ibc::pause());
        })
        .run()
        .map_err(|error| wasm_bindgen::JsValue::from_str(&error.to_string()))
}
