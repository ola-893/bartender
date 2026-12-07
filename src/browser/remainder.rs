use super::screen::{action, tr, translated, TermLine, DISPLAY_FAMILY};
use super::*;
use crate::intent::{human_units, INPUT_DECIMALS, ONYX};
use crate::remainder::{stake_limit, OptionStatus, RemainderOptions};

pub(super) fn request_options(
    state: &mut AppState,
    ctx: &mut ReducerContext<AppState>,
    order: QuoteRequest,
    selection: Option<Disposition>,
    previous_remainder: Option<u64>,
) {
    state.stage = Stage::Discovering;
    state.error = None;
    ctx.effects
        .app(
            REMAINDER,
            RemainderRequest {
                order,
                selection,
                previous_remainder,
            },
        )
        .on_ok(OptionsLoaded.into())
        .on_err(OptionsFailed.into());
}

#[fission_reducer(OptionsLoaded)]
pub(super) fn options_loaded(state: &mut AppState, ctx: &mut ReducerContext<AppState>) {
    if let (Stage::Discovering, Some(result)) = (&state.stage, ctx.input.job_ok(REMAINDER)) {
        state.stage = match result {
            RemainderResult::Options(options) => Stage::Choosing(options),
            RemainderResult::Review(review) => Stage::Reviewing(review),
        };
    }
}

#[fission_reducer(OptionsFailed)]
pub(super) fn options_failed(state: &mut AppState, ctx: &mut ReducerContext<AppState>) {
    if matches!(state.stage, Stage::Discovering) {
        state.stage = Stage::Draft;
        state.error = ctx.input.job_err(REMAINDER);
    }
}

#[fission_reducer(OpenOptions)]
pub(super) fn open_options(state: &mut AppState, ctx: &mut ReducerContext<AppState>) {
    if matches!(&state.stage, Stage::Reviewing(review) if review.terms.chain == ONYX && review.terms.stake_origin.is_none())
    {
        state.remainder_requested = true;
        quote_order(state, ctx);
    }
}

#[fission_reducer(ChooseRemainder)]
fn choose_remainder(state: &mut AppState, choice: Disposition, ctx: &mut ReducerContext<AppState>) {
    let (Stage::Choosing(options), Some(mut order), Some(signer)) = (
        &state.stage,
        state.pending_quote.clone(),
        tavern::signer(state),
    ) else {
        return;
    };
    let status = match choice {
        Disposition::Keep => &options.keep,
        Disposition::Stake => &options.stake,
    };
    if !matches!(status, OptionStatus::Eligible(_)) {
        return;
    }
    let previous = options.remainder;
    order.request.signer = signer;
    request_options(state, ctx, order, Some(choice), Some(previous));
}

#[fission_reducer(StakeFromReceipt)]
fn stake_from_receipt(
    state: &mut AppState,
    request: StakeOnlyRequest,
    ctx: &mut ReducerContext<AppState>,
) {
    if !matches!(
        state.stage,
        Stage::Draft | Stage::Confirmed { .. } | Stage::Reviewing(_) | Stage::Choosing(_)
    ) {
        return;
    }
    if state.cli_mode || state.account.is_none() {
        state.cli_mode = false;
        state.quote_after_connect = false;
        state.stake_after_connect = Some(request);
        state.stage = Stage::Draft;
        state.error = None;
        ctx.effects.navigate(tavern::Page::Cellar.path());
    } else {
        prepare_stake(state, ctx, request);
    }
}

pub(super) fn prepare_stake(
    state: &mut AppState,
    ctx: &mut ReducerContext<AppState>,
    request: StakeOnlyRequest,
) {
    ctx.effects.navigate(tavern::Page::Order.path());
    state.stage = Stage::Draft;
    state.conversation.clear();
    state.pending_quote = None;
    state.remainder_requested = false;
    state.text.clear();
    if !state.account.as_ref().is_some_and(|account| {
        account.chain == ONYX && account.address == request.source.terms.signer
    }) {
        state.error = Some("Connect the same Onyx wallet that received the GNS and open the Chalkboard receipt again.".into());
        return;
    }
    state.error = None;
    state.stage = Stage::Quoting;
    ctx.effects
        .app(STAKE_ONLY, request)
        .on_ok(StakeQuoted.into())
        .on_err(StakeQuoteFailed.into());
}

#[fission_reducer(StakeQuoted)]
pub(super) fn stake_quoted(state: &mut AppState, ctx: &mut ReducerContext<AppState>) {
    if let (Stage::Quoting, Some(review)) = (&state.stage, ctx.input.job_ok(STAKE_ONLY)) {
        state.stage = Stage::Reviewing(review);
        conversation::show_review(ctx);
    }
}

#[fission_reducer(StakeQuoteFailed)]
pub(super) fn stake_quote_failed(state: &mut AppState, ctx: &mut ReducerContext<AppState>) {
    if matches!(state.stage, Stage::Quoting) {
        state.stage = Stage::Draft;
        state.error = ctx.input.job_err(STAKE_ONLY);
    }
}

pub(super) struct DiscoveryPanel(pub RemainderOptions);

impl From<DiscoveryPanel> for Widget {
    fn from(panel: DiscoveryPanel) -> Self {
        let (ctx, view) = fission::build::current::<AppState>();
        let env = view.env();
        let theme = &env.theme.tokens;
        let options = panel.0;
        let remainder = human_units(options.remainder, 6);
        let changed = options
            .previous_remainder
            .filter(|previous| *previous != options.remainder);
        Column {
            gap: Some(theme.spacing.m),
            children: widgets![
                Text::new(tr("remainder_options"))
                    .size(theme.typography.heading1_size)
                    .family(DISPLAY_FAMILY)
                    .color(theme.colors.heading),
                TermLine("estimated_remainder", format!("{remainder} GNS")),
                if let Some(previous) = changed {
                    Text::new(
                        translated(env, "remainder_changed")
                            .replace("{before}", &human_units(previous, 6))
                            .replace("{after}", &remainder),
                    )
                    .wrap(true)
                    .into()
                } else {
                    super::screen::empty()
                },
                OptionCard(Disposition::Keep, options.keep, options.remainder),
                OptionCard(Disposition::Stake, options.stake, options.remainder),
                action(
                    "edit",
                    "discovery-edit",
                    ctx.bind(Edit, reduce!(edit)),
                    false,
                    true
                ),
            ],
            ..Default::default()
        }
        .into()
    }
}

struct OptionCard(Disposition, OptionStatus, u64);

impl From<OptionCard> for Widget {
    fn from(card: OptionCard) -> Self {
        let (ctx, view) = fission::build::current::<AppState>();
        let env = view.env();
        let theme = &env.theme.tokens;
        let keeping = card.0 == Disposition::Keep;
        let label = if keeping { "keep_gns" } else { "stake_gns" };
        let mut children = widgets![
            Text::new(tr(label))
                .weight(700)
                .size(theme.typography.body_large_size),
            TermLine(
                "option_minimum",
                if keeping { "0.000001 GNS" } else { "1 GNS" }.into()
            ),
            Text::new(tr(if keeping {
                "keep_access"
            } else {
                "stake_access"
            }))
            .wrap(true)
        ];
        match card.1 {
            OptionStatus::Eligible(cost) => children.extend(widgets![
                TermLine(
                    "option_receives",
                    format!(
                        "{} {}",
                        human_units(card.2, 6),
                        if keeping { "GNS" } else { "xGNS" }
                    )
                ),
                TermLine(
                    "fee",
                    format!("{} GNOT", human_units(cost.network_ugnot, INPUT_DECIMALS))
                ),
                TermLine(
                    "storage_estimate",
                    format!("{} GNOT", human_units(cost.storage_ugnot, INPUT_DECIMALS))
                ),
                action(
                    label,
                    label,
                    ctx.bind(ChooseRemainder(card.0), reduce!(choose_remainder)),
                    !keeping && view.state().cli_mode,
                    false
                ),
            ]),
            status => {
                let reason = match status {
                    OptionStatus::Fractional => translated(env, "stake_fractional"),
                    OptionStatus::BelowMinimum => translated(env, "stake_below_minimum"),
                    OptionStatus::Unavailable(reason) => reason,
                    OptionStatus::Eligible(_) => unreachable!(),
                };
                children.push(TermLine("option_unavailable", reason).into());
            }
        }
        Container::new(Column {
            gap: Some(theme.spacing.s),
            children,
            ..Default::default()
        })
        .padding_all(theme.spacing.m)
        .border(theme.colors.border, 1.0)
        .border_radius(theme.radii.medium)
        .into()
    }
}

pub(super) struct ReceiptRemainder(pub Terms, pub Receipt, pub Option<String>);

impl From<ReceiptRemainder> for Widget {
    fn from(row: ReceiptRemainder) -> Self {
        if row.0.chain != ONYX || row.1.staked.is_some() || row.1.signer_amount == 0 {
            return super::screen::empty();
        }
        let (ctx, view) = fission::build::current::<AppState>();
        if !view
            .state()
            .market
            .as_ref()
            .is_some_and(|market| market.stake_guard.is_some())
        {
            return super::screen::empty();
        }
        match stake_limit(row.1.signer_amount) {
            Ok(()) => action(
                "stake_receipt",
                "stake-receipt",
                ctx.bind(
                    StakeFromReceipt(StakeOnlyRequest {
                        source: ConfirmRequest {
                            terms: row.0,
                            hash: row.2,
                        },
                    }),
                    reduce!(stake_from_receipt),
                ),
                false,
                true,
            ),
            Err(OptionStatus::BelowMinimum) => {
                Text::new(tr("stake_below_minimum")).wrap(true).into()
            }
            Err(_) => Text::new(tr("stake_fractional")).wrap(true).into(),
        }
    }
}
