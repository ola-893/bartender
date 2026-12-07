use fission::op::{AlignItems, Fill, FlexWrap, JustifyContent};
use fission::prelude::*;

use super::*;
use crate::intent::{human_units, split, Review, INPUT_DECIMALS};
use crate::workflow::Stage;

pub(super) struct OrderPanel {
    pub width: f32,
    pub conversation_height: f32,
}

impl From<OrderPanel> for Widget {
    fn from(panel: OrderPanel) -> Self {
        let (ctx, view) = fission::build::current::<AppState>();
        let state = view.state();
        let theme = &view.env().theme.tokens;
        if state.ibc.visible {
            return super::ibc::TransferPanel.into();
        }
        let body: Widget = match &state.stage {
            Stage::Draft => Widget::from(IntentForm),
            Stage::Interpreting => progress("interpreting"),
            Stage::Exploring => progress("exploring"),
            Stage::Quoting => progress("quoting"),
            Stage::ReviewingSolana(review) => super::solana_ui::SolReview(review.clone()).into(),
            Stage::SigningSolana(_) => progress("sol_wait_phantom"),
            Stage::Discovering => progress("quoting"),
            Stage::Choosing(options) => super::remainder::DiscoveryPanel(options.clone()).into(),
            Stage::Reviewing(review) => ReviewPanel {
                review: review.clone(),
                width: panel.width,
            }
            .into(),
            Stage::Signing(_) => progress(if state.cli_mode {
                "pending_export"
            } else {
                "pending_wallet"
            }),
            Stage::Confirming { review, hash } => Column {
                gap: Some(theme.spacing.m),
                children: widgets![
                    if state.checking {
                        progress("checking")
                    } else {
                        Text::new(tr(if state.exported {
                            "pending_cli"
                        } else {
                            "pending_chain"
                        }))
                        .into()
                    },
                    if let Some(hash) = hash {
                        TermLine("hash", hash.clone()).into()
                    } else {
                        Widget::from(Spacer::default())
                    },
                    action(
                        "check",
                        "confirm",
                        ctx.bind(Check, reduce!(check)),
                        state.checking,
                        false
                    ),
                    if super::now() >= review.terms.expires_at + 60 {
                        action(
                            "new",
                            "reset",
                            ctx.bind(Edit, reduce!(edit)),
                            state.checking,
                            true,
                        )
                    } else {
                        Widget::from(Spacer::default())
                    }
                ],
                ..Default::default()
            }
            .into(),
            Stage::Confirmed {
                receipt,
                hash,
                terms,
            } => Column {
                gap: Some(theme.spacing.l),
                children: widgets![
                    Text::new(tr("done"))
                        .size(26.0)
                        .weight(700)
                        .color(theme.colors.success),
                    Text::new(if terms.stake_origin.is_some() {
                        format!(
                            "{} xGNS",
                            human_units(receipt.staked.unwrap_or_default(), terms.output_decimals)
                        )
                    } else {
                        format!(
                            "{} {}",
                            human_units(receipt.output, terms.output_decimals),
                            terms.output_symbol
                        )
                    })
                    .size(32.0)
                    .weight(700)
                    .color(theme.colors.heading),
                    if terms.stake_origin.is_some() {
                        empty()
                    } else {
                        TermLine(
                            "recipient",
                            format!(
                                "{} {} · {}",
                                human_units(receipt.recipient_amount, terms.output_decimals),
                                terms.output_symbol,
                                terms.recipient
                            ),
                        )
                        .into()
                    },
                    TermLine(
                        if receipt.staked.is_some() {
                            "position"
                        } else {
                            "signer"
                        },
                        if let Some(staked) = receipt.staked {
                            format!(
                                "{} xGNS · {}",
                                human_units(staked, terms.output_decimals),
                                terms.signer
                            )
                        } else {
                            format!(
                                "{} {} · {}",
                                human_units(receipt.signer_amount, terms.output_decimals),
                                terms.output_symbol,
                                terms.signer
                            )
                        }
                    ),
                    if let Some(hash) = hash {
                        TermLine("hash", hash.clone()).into()
                    } else {
                        Widget::from(Spacer::default())
                    },
                    super::remainder::ReceiptRemainder(
                        terms.clone(),
                        receipt.clone(),
                        hash.clone()
                    ),
                    action("new", "reset", ctx.bind(Edit, reduce!(edit)), false, false)
                ],
                ..Default::default()
            }
            .into(),
        };
        let mut children = Vec::new();
        if !state.conversation.is_empty() {
            children.push(super::conversation::Conversation { width: panel.width }.into());
        }
        if let Some(error) = &state.error {
            children.push(
                Text::new(error.clone())
                    .size(theme.typography.body_medium_size)
                    .color(theme.colors.warning)
                    .into(),
            );
        }
        let chatting = !state.conversation.is_empty()
            && (state.stage.is_review()
                || matches!(
                    state.stage,
                    Stage::Draft
                        | Stage::Interpreting
                        | Stage::Exploring
                        | Stage::Quoting
                        | Stage::Discovering
                ));
        if chatting {
            if !matches!(state.stage, Stage::Draft) {
                children.push(if state.stage.is_review() {
                    body.id(WidgetId::explicit(super::conversation::REVIEW_CARD))
                } else {
                    body
                });
            }
            return Container::new(Column {
                gap: Some(theme.spacing.m),
                children: widgets![
                    Scroll {
                        id: Some(WidgetId::explicit(super::conversation::TRANSCRIPT)),
                        height: Some(
                            panel.conversation_height
                                - if panel.width < 380.0 { 198.0 } else { 156.0 }
                        ),
                        child: Some(
                            Column {
                                gap: Some(theme.spacing.m),
                                children,
                                ..Default::default()
                            }
                            .into()
                        ),
                        show_scrollbar: false,
                        semantic_label: Some(translated(view.env(), "conversation")),
                        ..Default::default()
                    },
                    IntentForm,
                ],
                ..Default::default()
            })
            .into();
        }
        children.push(body);
        let column = Column {
            gap: Some(theme.spacing.m),
            children,
            ..Default::default()
        };
        column.into()
    }
}

struct IntentForm;

impl From<IntentForm> for Widget {
    fn from(_: IntentForm) -> Self {
        let (ctx, view) = fission::build::current::<AppState>();
        let state = view.state();
        let theme = &view.env().theme.tokens;
        let has_request = !state.text.trim().is_empty();
        let ready = state.pending_quote.is_some() || state.solana.draft.is_some();
        let busy = !state.stage.accepts_message();
        let disabled = busy
            || state.connecting
            || state.solana.connecting
            || (!has_request && (!ready || state.stage.is_review()));
        let connected = tavern::signer(state).is_some();
        let (label, submit) = if state.stage.is_review() {
            ("send_order", ctx.bind(Prepare, reduce!(prepare)))
        } else if state.solana.draft.is_some() && !has_request {
            (
                if state.solana.account.is_some() {
                    "sol_review_title"
                } else {
                    "sol_connect"
                },
                ctx.bind(Prepare, reduce!(prepare)),
            )
        } else if ready && !has_request && !connected {
            (
                "connect_to_quote",
                ctx.bind(ConnectForQuote, reduce!(connect_for_quote)),
            )
        } else {
            (
                if ready && !has_request {
                    "prepare"
                } else {
                    "send_order"
                },
                ctx.bind(Prepare, reduce!(prepare)),
            )
        };
        let quote = Button {
            child: Some(Text::new(tr(label)).into()),
            on_press: Some(submit),
            disabled,
            size: ComponentSize::Sm,
            variant: if disabled {
                ButtonVariant::Outline
            } else {
                ButtonVariant::Filled
            },
            ..Default::default()
        }
        .semantics_identifier("bartender.prepare");
        let field = TextInput {
            id: Some(WidgetId::explicit("bartender.request")),
            semantics_identifier: Some("bartender.request".into()),
            value: state.text.clone(),
            placeholder: Some(tr(if state.conversation.is_empty() {
                "request"
            } else {
                "reply"
            })),
            on_input: Some(ctx.bind(EditIntent, reduce!(edit_intent))),
            multiline: true,
            read_only: busy,
            height: Some(74.0),
            borderless: true,
            padding: Some([
                theme.spacing.s,
                theme.spacing.s,
                theme.spacing.xs,
                theme.spacing.xs,
            ]),
            font_size: Some(theme.typography.body_large_size),
            text_color: Some(theme.colors.text_primary),
            placeholder_color: Some(theme.colors.text_secondary),
            cursor_color: Some(theme.colors.focus_ring),
            selection_text_color: Some(theme.colors.on_primary),
            selection_color: Some(theme.colors.primary),
            ..Default::default()
        };
        let composer = Container::new(Column {
            gap: Some(theme.spacing.xs),
            children: widgets![
                field,
                Row {
                    gap: Some(theme.spacing.xs),
                    justify_content: JustifyContent::SpaceBetween,
                    align_items: AlignItems::Center,
                    wrap: FlexWrap::Wrap,
                    children: widgets![
                        super::model_picker::ModelPicker,
                        Row {
                            gap: Some(theme.spacing.xs),
                            align_items: AlignItems::Center,
                            children: widgets![
                                if state.conversation.is_empty() {
                                    empty()
                                } else {
                                    action(
                                        "new",
                                        "start-over",
                                        ctx.bind(NewConversation, reduce!(new_conversation)),
                                        busy,
                                        true,
                                    )
                                },
                                quote
                            ],
                            ..Default::default()
                        }
                    ],
                    ..Default::default()
                },
            ],
            ..Default::default()
        })
        .padding_all(theme.spacing.m)
        .bg(theme.colors.surface)
        .border(theme.colors.border, 1.0)
        .border_radius(theme.radii.large);
        Column {
            gap: Some(theme.spacing.m),
            children: widgets![
                composer,
                if state.conversation.is_empty() {
                    super::prompts::StarterPrompts.into()
                } else {
                    empty()
                },
            ],
            ..Default::default()
        }
        .into()
    }
}

pub(super) fn signer_field() -> Widget {
    let (ctx, view) = fission::build::current::<AppState>();
    let colors = &view.env().theme.tokens.colors;
    TextInput {
        id: Some(WidgetId::explicit("bartender.cli-address")),
        background_fill: Some(Fill::Solid(colors.surface)),
        border_color: Some(colors.border),
        focus_border_color: Some(colors.focus_ring),
        selection_color: Some(colors.primary),
        selection_text_color: Some(colors.on_primary),
        semantics_identifier: Some("bartender.cli-address".into()),
        label: Some(tr("cli_address")),
        value: view.state().cli_address.clone(),
        on_input: Some(ctx.bind(EditSigner, reduce!(edit_signer))),
        ..Default::default()
    }
    .into()
}

pub(super) fn wallet_actions() -> Widget {
    let (ctx, view) = fission::build::current::<AppState>();
    let state = view.state();
    Row {
        gap: Some(view.env().theme.tokens.spacing.s),
        wrap: fission::op::FlexWrap::Wrap,
        children: widgets![
            action(
                if state.connecting {
                    "connecting"
                } else {
                    "connect"
                },
                "connect",
                ctx.bind(Connect, reduce!(connect)),
                state.connecting || state.market.is_none(),
                false
            ),
            action(
                "use_cli",
                "wallet-mode",
                ctx.bind(SelectCli, reduce!(select_cli)),
                state.connecting,
                true
            )
        ],
        ..Default::default()
    }
    .into()
}

pub(super) const DISPLAY_FAMILY: &str = "Instrument Serif";

pub(super) fn empty() -> Widget {
    Widget::from(Spacer::default())
}

struct ReviewPanel {
    review: Review,
    width: f32,
}

impl From<ReviewPanel> for Widget {
    fn from(panel: ReviewPanel) -> Self {
        if panel.review.terms.stake_origin.is_some() {
            return StakeOnlyReview(panel.review).into();
        }
        let (ctx, view) = fission::build::current::<AppState>();
        let theme = &view.env().theme.tokens;
        let review = panel.review;
        let terms = review.terms;
        let estimate = review.estimated_output;
        let share = split(estimate, terms.split_bps);
        let staking = terms.stake.is_some();
        let discovery = terms.chain == crate::intent::ONYX && view.state().pending_quote.is_some();
        let token = |amount| {
            format!(
                "{} {}",
                human_units(amount, terms.output_decimals),
                terms.output_symbol
            )
        };
        let date = js_sys::Date::new(&wasm_bindgen::JsValue::from_f64(
            terms.expires_at as f64 * 1000.0,
        ));
        let term_width = (panel.width - 2.0 * theme.spacing.l - theme.spacing.m) / 2.0;
        let terms_grid = |left: TermLine, right: TermLine| Row {
            align_items: AlignItems::Start,
            gap: Some(theme.spacing.m),
            children: widgets![
                Container::new(left).width(term_width),
                Container::new(right).width(term_width),
            ],
            ..Default::default()
        };
        let rule = || {
            Container::new(Spacer::default())
                .height(1.0)
                .bg(theme.colors.divider)
        };
        Column {
            gap: Some(theme.spacing.m),
            children: widgets![
                Text::new(tr(if staking { "review_stake" } else { "review" }))
                    .size(theme.typography.heading1_size)
                    .family(DISPLAY_FAMILY)
                    .wrap(true)
                    .color(theme.colors.heading),
                terms_grid(
                    TermLine(
                        "pay",
                        format!("{} GNOT", human_units(terms.input_amount, INPUT_DECIMALS)),
                    ),
                    TermLine("estimate", token(estimate)),
                ),
                terms_grid(
                    TermLine("minimum", token(terms.minimum_output)),
                    TermLine(
                        "fee",
                        format!(
                            "{} GNOT",
                            human_units(review.estimated_fee_ugnot, INPUT_DECIMALS)
                        ),
                    ),
                ),
                if view.state().cli_mode {
                    TermLine("gas_limit", review.gas_wanted.to_string()).into()
                } else {
                    empty()
                },
                if let Some(storage) = review.estimated_storage_ugnot {
                    TermLine(
                        "storage_estimate",
                        format!("{} GNOT", human_units(storage, INPUT_DECIMALS)),
                    )
                    .into()
                } else {
                    empty()
                },
                rule(),
                terms_grid(
                    TermLine(
                        "share",
                        format!("{}% · {}", human_units(terms.split_bps, 2), token(share)),
                    ),
                    if let Some(stake) = &terms.stake {
                        let value = human_units(stake.amount, terms.output_decimals);
                        TermLine("stake_amount", format!("{value} GNS → {value} xGNS"))
                    } else {
                        TermLine("keep", token(estimate - share))
                    },
                ),
                TermLine("recipient", terms.recipient),
                TermLine("signer", terms.signer),
                if staking {
                    TermLine("stake_destination", crate::plan::STAKER.into()).into()
                } else {
                    empty()
                },
                rule(),
                terms_grid(
                    TermLine("network", review_network(view.env(), terms.chain)),
                    TermLine(
                        "pool",
                        format!("{}%", human_units(u64::from(terms.fee_tier), 4)),
                    ),
                ),
                TermLine("input", terms.input_path),
                TermLine("output", terms.output_path),
                TermLine("realm", terms.realm),
                TermLine(
                    "expires",
                    date.to_iso_string()
                        .as_string()
                        .unwrap_or_else(|| terms.expires_at.to_string())
                ),
                TermLine(
                    "review_checks",
                    translated(view.env(), "review_checks_detail")
                ),
                Text::new(tr(if staking {
                    "review_stake_help"
                } else if view.state().cli_mode {
                    "review_cli_help"
                } else {
                    "review_help"
                }))
                .size(14.0)
                .wrap(true)
                .color(theme.colors.text_secondary),
                Row {
                    gap: Some(theme.spacing.s),
                    justify_content: JustifyContent::End,
                    wrap: FlexWrap::Wrap,
                    children: widgets![
                        action("edit", "edit", ctx.bind(Edit, reduce!(edit)), false, true),
                        if discovery {
                            action(
                                "remainder_options",
                                "remainder-options",
                                ctx.bind(
                                    super::remainder::OpenOptions,
                                    reduce!(super::remainder::open_options),
                                ),
                                false,
                                true,
                            )
                        } else {
                            empty()
                        },
                        action(
                            if view.state().cli_mode && !staking {
                                "export"
                            } else {
                                "sign"
                            },
                            "sign",
                            ctx.bind(Sign, reduce!(sign)),
                            false,
                            false
                        ),
                    ],
                    ..Default::default()
                }
            ],
            ..Default::default()
        }
        .into()
    }
}

struct StakeOnlyReview(Review);

impl From<StakeOnlyReview> for Widget {
    fn from(widget: StakeOnlyReview) -> Self {
        let (ctx, view) = fission::build::current::<AppState>();
        let theme = &view.env().theme.tokens;
        let review = widget.0;
        let terms = review.terms;
        let stake = terms.stake.expect("stake-only review has stake terms");
        let amount = human_units(stake.amount, terms.output_decimals);
        Column {
            gap: Some(theme.spacing.m),
            children: widgets![
                Text::new(tr("review_stake_only"))
                    .size(theme.typography.heading1_size)
                    .family(DISPLAY_FAMILY)
                    .color(theme.colors.heading),
                TermLine("stake_amount", format!("{amount} GNS → {amount} xGNS")),
                TermLine("signer", terms.signer),
                TermLine("stake_destination", crate::plan::STAKER.into()),
                TermLine("network", review_network(view.env(), terms.chain)),
                TermLine(
                    "fee",
                    format!(
                        "{} GNOT",
                        human_units(review.estimated_fee_ugnot, INPUT_DECIMALS)
                    )
                ),
                TermLine(
                    "storage_estimate",
                    format!(
                        "{} GNOT",
                        human_units(
                            review.estimated_storage_ugnot.unwrap_or_default(),
                            INPUT_DECIMALS
                        )
                    )
                ),
                TermLine("source_receipt", terms.stake_origin.unwrap_or_default()),
                Text::new(tr("stake_access")).wrap(true),
                Row {
                    gap: Some(theme.spacing.s),
                    justify_content: JustifyContent::End,
                    wrap: FlexWrap::Wrap,
                    children: widgets![
                        action(
                            "edit",
                            "edit-stake",
                            ctx.bind(Edit, reduce!(edit)),
                            false,
                            true
                        ),
                        action(
                            "sign",
                            "sign-stake",
                            ctx.bind(Sign, reduce!(sign)),
                            false,
                            false
                        )
                    ],
                    ..Default::default()
                }
            ],
            ..Default::default()
        }
        .into()
    }
}

pub(super) struct TermLine(pub(super) &'static str, pub(super) String);

impl From<TermLine> for Widget {
    fn from(line: TermLine) -> Self {
        let (_, view) = fission::build::current::<AppState>();
        let colors = &view.env().theme.tokens.colors;
        Column {
            gap: Some(view.env().theme.tokens.spacing.xs),
            children: widgets![
                Text::new(tr(line.0))
                    .wrap(true)
                    .size(13.0)
                    .color(colors.text_secondary),
                Text::new(wrappable(&line.1))
                    .wrap(true)
                    .size(16.0)
                    .color(colors.text_primary),
            ],
            ..Default::default()
        }
        .into()
    }
}

pub(super) fn wrappable(value: &str) -> String {
    let mut run = 0;
    let mut visible = String::with_capacity(value.len());
    for ch in value.chars() {
        if ch.is_whitespace() || matches!(ch, '/' | '.') {
            run = 0;
        } else if run == 20 {
            visible.push('\u{200b}');
            run = 0;
        }
        visible.push(ch);
        run += 1;
    }
    visible
}

pub(super) fn tr(key: &str) -> TextContent {
    TextContent::Key(key.into())
}

pub(super) fn translated(env: &Env, key: &str) -> String {
    env.i18n.get(&env.locale, key).unwrap_or(key).to_owned()
}

fn review_network(env: &Env, chain: String) -> String {
    if chain == crate::intent::ONYX {
        format!("{} ({chain})", translated(env, "gno_onyx_title"))
    } else {
        chain
    }
}

pub(super) fn action(
    label: &str,
    id: &str,
    on_press: ActionEnvelope,
    disabled: bool,
    secondary: bool,
) -> Widget {
    Button {
        child: Some(Text::new(tr(label)).into()),
        on_press: Some(on_press),
        disabled,
        variant: if secondary {
            ButtonVariant::Outline
        } else {
            ButtonVariant::Filled
        },
        ..Default::default()
    }
    .semantics_identifier(format!("bartender.{id}"))
    .into()
}

fn progress(label: &str) -> Widget {
    Column {
        gap: Some(12.0),
        children: widgets![CircularProgress::default(), Text::new(tr(label)).size(16.0)],
        ..Default::default()
    }
    .into()
}
