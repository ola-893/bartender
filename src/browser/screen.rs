use fission::prelude::*;

use super::*;
use crate::intent::{human_units, split, Review, INPUT_DECIMALS, LOCAL};
use crate::workflow::Stage;

#[derive(Clone)]
pub struct BartenderScreen;

impl From<BartenderScreen> for Widget {
    fn from(_: BartenderScreen) -> Self {
        let (ctx, view) = fission::build::current::<AppState>();
        ctx.register::<Started, _>(reduce!(started));
        ctx.register::<MarketLoaded, _>(reduce!(market_loaded));
        ctx.register::<MarketFailed, _>(reduce!(market_failed));
        ctx.register::<WalletConnected, _>(reduce!(wallet_connected));
        ctx.register::<WalletFailed, _>(reduce!(wallet_failed));
        ctx.register::<Interpreted, _>(reduce!(interpreted));
        ctx.register::<InterpretFailed, _>(reduce!(interpret_failed));
        ctx.register::<Quoted, _>(reduce!(quoted));
        ctx.register::<QuoteFailed, _>(reduce!(quote_failed));
        ctx.register::<Exported, _>(reduce!(exported));
        ctx.register::<ExportFailed, _>(reduce!(export_failed));
        ctx.register::<WalletSubmitted, _>(reduce!(wallet_submitted));
        ctx.register::<SignatureFailed, _>(reduce!(signature_failed));
        ctx.register::<ReceiptChecked, _>(reduce!(receipt_checked));
        ctx.register::<ConfirmationFailed, _>(reduce!(confirmation_failed));
        let state = view.state();
        let theme = &view.env().theme.tokens;
        let viewport = web_sys::window()
            .and_then(|window| window.inner_width().ok())
            .and_then(|width| width.as_f64())
            .unwrap_or(800.0) as f32;
        let narrow = viewport < 560.0;
        let margin = ((viewport - 728.0) / 2.0).max(if narrow { 16.0 } else { 36.0 });
        let label = state
            .market
            .as_ref()
            .map(|market| {
                if market.chain == LOCAL {
                    "local"
                } else {
                    "onyx"
                }
            })
            .unwrap_or("network_loading");
        let body = match &state.stage {
            Stage::Draft => Widget::from(IntentForm),
            Stage::Interpreting => progress("interpreting"),
            Stage::Quoting => progress("quoting"),
            Stage::Reviewing(review) => ReviewPanel(review.clone()).into(),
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
                    Text::new(format!(
                        "{} {}",
                        human_units(receipt.output, terms.output_decimals),
                        terms.output_symbol
                    ))
                    .size(32.0)
                    .weight(700)
                    .color(theme.colors.heading),
                    TermLine(
                        "recipient",
                        format!(
                            "{} {} · {}",
                            human_units(receipt.recipient_amount, terms.output_decimals),
                            terms.output_symbol,
                            terms.recipient
                        )
                    ),
                    TermLine(
                        "signer",
                        format!(
                            "{} {} · {}",
                            human_units(receipt.signer_amount, terms.output_decimals),
                            terms.output_symbol,
                            terms.signer
                        )
                    ),
                    if let Some(hash) = hash {
                        TermLine("hash", hash.clone()).into()
                    } else {
                        Widget::from(Spacer::default())
                    },
                    action("new", "reset", ctx.bind(Edit, reduce!(edit)), false, false)
                ],
                ..Default::default()
            }
            .into(),
        };
        Scroll {
            width: Some(viewport),
            child: Some(
                Container::new(Column {
                    gap: Some(theme.spacing.xl),
                    children: widgets![
                        Column {
                            gap: Some(theme.spacing.s),
                            children: widgets![
                                Text::new(tr("title"))
                                    .size(18.0)
                                    .weight(700)
                                    .color(theme.colors.primary),
                                Text::new(tr(label))
                                    .size(13.0)
                                    .color(theme.colors.text_secondary)
                            ],
                            ..Default::default()
                        },
                        SemanticsRegion::new(Column {
                            gap: Some(theme.spacing.s),
                            children: widgets![
                                Text::new(tr("hero"))
                                    .size(if narrow { 34.0 } else { 52.0 })
                                    .weight(700)
                                    .color(theme.colors.heading),
                                Text::new(tr("intro"))
                                    .size(17.0)
                                    .color(theme.colors.text_secondary),
                            ],
                            ..Default::default()
                        })
                        .label("Bartender"),
                        Container::new(Column {
                            gap: Some(theme.spacing.m),
                            children: widgets![
                                if let Some(error) = &state.error {
                                    Text::new(error.clone())
                                        .size(15.0)
                                        .color(theme.colors.warning)
                                        .into()
                                } else {
                                    Widget::from(Spacer::default())
                                },
                                body
                            ],
                            ..Default::default()
                        })
                        .bg(theme.colors.surface)
                        .padding_all(if narrow { 18.0 } else { 32.0 })
                        .border_radius(theme.radii.large),
                    ],
                    ..Default::default()
                })
                .width(viewport)
                .bg(theme.colors.background)
                .padding([margin, margin, if narrow { 16.0 } else { 36.0 }, 36.0])
                .into(),
            ),
            flex_grow: 1.0,
            ..Default::default()
        }
        .into()
    }
}

struct IntentForm;

impl From<IntentForm> for Widget {
    fn from(_: IntentForm) -> Self {
        let (ctx, view) = fission::build::current::<AppState>();
        let state = view.state();
        let theme = &view.env().theme.tokens;
        let token = state
            .market
            .as_ref()
            .map(|market| market.symbol.as_str())
            .unwrap_or("GNS");
        Column {
            gap: Some(theme.spacing.m),
            children: widgets![
                TextInput {
                    id: Some(WidgetId::explicit("bartender.request")),
                    semantics_identifier: Some("bartender.request".into()),
                    label: Some(tr("request")),
                    value: state.text.clone(),
                    placeholder: Some(TextContent::Literal(
                        translated(view.env(), "example").replace("{token}", token)
                    )),
                    on_input: Some(ctx.bind(EditIntent, reduce!(edit_intent))),
                    multiline: true,
                    height: Some(136.0),
                    ..Default::default()
                },
                Text::new(tr("hint"))
                    .size(13.0)
                    .color(theme.colors.text_secondary),
                if let Some(account) = &state.account {
                    Widget::from(TermLine("signer", account.address.clone()))
                } else {
                    Widget::from(Spacer::default())
                },
                if state.cli_mode {
                    Widget::from(TextInput {
                        id: Some(WidgetId::explicit("bartender.cli-address")),
                        semantics_identifier: Some("bartender.cli-address".into()),
                        label: Some(tr("cli_address")),
                        value: state.cli_address.clone(),
                        on_input: Some(ctx.bind(EditSigner, reduce!(edit_signer))),
                        ..Default::default()
                    })
                } else {
                    Widget::from(Spacer::default())
                },
                if state.cli_mode || state.account.is_some() {
                    action(
                        "prepare",
                        "prepare",
                        ctx.bind(Prepare, reduce!(prepare)),
                        state.market.is_none() || state.text.trim().is_empty(),
                        false,
                    )
                } else {
                    action(
                        if state.connecting {
                            "connecting"
                        } else {
                            "connect"
                        },
                        "connect",
                        ctx.bind(Connect, reduce!(connect)),
                        state.connecting || state.market.is_none(),
                        false,
                    )
                },
                if state.account.is_some() {
                    action(
                        "connect",
                        "reconnect",
                        ctx.bind(Connect, reduce!(connect)),
                        state.connecting,
                        true,
                    )
                } else {
                    Widget::from(Spacer::default())
                },
                action(
                    if state.cli_mode {
                        "use_adena"
                    } else {
                        "use_cli"
                    },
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
}

struct ReviewPanel(Review);

impl From<ReviewPanel> for Widget {
    fn from(panel: ReviewPanel) -> Self {
        let (ctx, view) = fission::build::current::<AppState>();
        let theme = &view.env().theme.tokens;
        let review = panel.0;
        let terms = review.terms;
        let estimate = review.estimated_output;
        let share = split(estimate, terms.split_bps);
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
        Column {
            gap: Some(theme.spacing.m),
            children: widgets![
                Text::new(tr("review"))
                    .size(26.0)
                    .weight(700)
                    .color(theme.colors.heading),
                TermLine(
                    "pay",
                    format!("{} GNOT", human_units(terms.input_amount, INPUT_DECIMALS))
                ),
                TermLine("estimate", token(estimate)),
                TermLine("minimum", token(terms.minimum_output)),
                TermLine(
                    "share",
                    format!(
                        "{}% ({} bps) · {}",
                        human_units(terms.split_bps, 2),
                        terms.split_bps,
                        token(share)
                    )
                ),
                TermLine("keep", token(estimate - share)),
                TermLine("recipient", terms.recipient),
                TermLine("signer", terms.signer),
                TermLine("network", terms.chain),
                TermLine(
                    "pool",
                    format!("{}%", human_units(u64::from(terms.fee_tier), 4))
                ),
                TermLine("input", terms.input_path),
                TermLine("output", terms.output_path),
                TermLine(
                    "expires",
                    date.to_iso_string()
                        .as_string()
                        .unwrap_or_else(|| terms.expires_at.to_string())
                ),
                TermLine(
                    "fee",
                    format!(
                        "{} GNOT",
                        human_units(review.estimated_fee_ugnot, INPUT_DECIMALS)
                    )
                ),
                TermLine("realm", terms.realm),
                Text::new(tr(if view.state().cli_mode {
                    "review_cli_help"
                } else {
                    "review_help"
                }))
                .size(14.0)
                .color(theme.colors.text_secondary),
                action(
                    if view.state().cli_mode {
                        "export"
                    } else {
                        "sign"
                    },
                    "sign",
                    ctx.bind(Sign, reduce!(sign)),
                    false,
                    false
                ),
                action("edit", "edit", ctx.bind(Edit, reduce!(edit)), false, true)
            ],
            ..Default::default()
        }
        .into()
    }
}

struct TermLine(&'static str, String);

impl From<TermLine> for Widget {
    fn from(line: TermLine) -> Self {
        let (_, view) = fission::build::current::<AppState>();
        let colors = &view.env().theme.tokens.colors;
        Column {
            gap: Some(view.env().theme.tokens.spacing.xs),
            children: widgets![
                Text::new(tr(line.0))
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

fn wrappable(value: &str) -> String {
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

fn tr(key: &str) -> TextContent {
    TextContent::Key(key.into())
}

fn translated(env: &Env, key: &str) -> String {
    env.i18n.get(&env.locale, key).unwrap_or(key).to_owned()
}

fn action(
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
