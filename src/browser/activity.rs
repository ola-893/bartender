use super::history::Entry;
use super::screen::{action, tr, wrappable, TermLine, DISPLAY_FAMILY};
use super::tavern::{filter_ledger, toggle_receipt, FilterLedger, LedgerFilter, ToggleReceipt};
use super::*;
use crate::intent::{human_units, INPUT_DECIMALS};

pub(super) struct Chalkboard;

impl From<Chalkboard> for Widget {
    fn from(_: Chalkboard) -> Self {
        let (_, view) = fission::build::current::<AppState>();
        let state = view.state();
        let theme = &view.env().theme.tokens;
        let mut children = widgets![Row {
            align_items: fission::op::AlignItems::Center,
            justify_content: fission::op::JustifyContent::SpaceBetween,
            wrap: fission::op::FlexWrap::Wrap,
            gap: Some(theme.spacing.s),
            children: widgets![
                Text::new(tr("nav_chalkboard"))
                    .size(theme.typography.heading1_size)
                    .family(DISPLAY_FAMILY)
                    .color(theme.colors.heading),
                Row {
                    gap: Some(theme.spacing.xs),
                    children: widgets![
                        LedgerTab(LedgerFilter::Barters),
                        LedgerTab(LedgerFilter::Payments),
                    ],
                    ..Default::default()
                },
            ],
            ..Default::default()
        }];
        if let Some(error) = &state.history_error {
            children.push(Text::new(error.clone()).color(theme.colors.warning).into());
        }
        let entries: Vec<_> = state
            .history
            .iter()
            .filter(|entry| {
                state.market.as_ref().is_some_and(|market| {
                    market.chain == entry.terms.chain && market.realm == entry.terms.realm
                }) && (state.filter == LedgerFilter::Barters || entry.receipt.recipient_amount > 0)
            })
            .take(50)
            .collect();
        if entries.is_empty() && state.solana.entries.is_empty() && state.ibc.entries.is_empty() {
            children.push(
                Text::new(tr("ledger_empty"))
                    .size(theme.typography.body_medium_size)
                    .color(theme.colors.text_secondary)
                    .into(),
            );
        } else {
            for entry in entries {
                children.push(
                    Composite {
                        id: Some(WidgetId::explicit(&entry.key())),
                        child: LedgerRow(entry.clone(), state.filter).into(),
                        ..Default::default()
                    }
                    .into(),
                );
            }
        }
        children.push(super::solana_ui::SolLedger.into());
        children.extend(super::ibc::chalkboard(&state.ibc));
        Container::new(Column {
            gap: Some(theme.spacing.m),
            children,
            ..Default::default()
        })
        .bg(theme.colors.surface_sunken)
        .border(theme.colors.border, 1.0)
        .border_radius(theme.radii.large)
        .padding_all(theme.spacing.l)
        .into()
    }
}

struct LedgerTab(LedgerFilter);

impl From<LedgerTab> for Widget {
    fn from(tab: LedgerTab) -> Self {
        let (ctx, view) = fission::build::current::<AppState>();
        let active = tab.0 == view.state().filter;
        let (label, id) = match tab.0 {
            LedgerFilter::Barters => ("ledger_barters", "bartender.filter-barters"),
            LedgerFilter::Payments => ("ledger_payments", "bartender.filter-payments"),
        };
        Button {
            child: Some(Text::new(tr(label)).into()),
            on_press: Some(ctx.bind(FilterLedger(tab.0), reduce!(filter_ledger))),
            variant: if active {
                ButtonVariant::Filled
            } else {
                ButtonVariant::Ghost
            },
            size: ComponentSize::Sm,
            ..Default::default()
        }
        .semantics_identifier(id)
        .into()
    }
}

struct LedgerRow(Entry, LedgerFilter);

impl From<LedgerRow> for Widget {
    fn from(row: LedgerRow) -> Self {
        let (ctx, view) = fission::build::current::<AppState>();
        let theme = &view.env().theme.tokens;
        let entry = row.0;
        let key = entry.key();
        let terms = &entry.terms;
        let amount = |value| {
            format!(
                "{} {}",
                human_units(value, terms.output_decimals),
                terms.output_symbol
            )
        };
        let expanded = view.state().expanded_receipt.as_ref() == Some(&key);
        let primary = if row.1 == LedgerFilter::Payments {
            format!(
                "{}  ·  {}",
                amount(entry.receipt.recipient_amount),
                short_address(&terms.recipient)
            )
        } else if terms.stake_origin.is_some() {
            format!(
                "{} xGNS",
                human_units(
                    entry.receipt.staked.unwrap_or_default(),
                    terms.output_decimals
                )
            )
        } else {
            format!(
                "{} GNOT / {}",
                human_units(terms.input_amount, INPUT_DECIMALS),
                amount(entry.receipt.output)
            )
        };
        let date = js_sys::Date::new(&wasm_bindgen::JsValue::from_f64(
            entry.observed_at as f64 * 1000.0,
        ))
        .to_iso_string()
        .as_string()
        .and_then(|stamp| stamp.get(..10).map(str::to_owned))
        .unwrap_or_default();
        let mut children = widgets![
            Text::new(primary)
                .size(theme.typography.body_large_size)
                .weight(600)
                .color(theme.colors.heading),
            Text::new(date)
                .size(theme.typography.font_size_xs)
                .color(theme.colors.text_secondary),
            action(
                if expanded { "hide_details" } else { "details" },
                &format!("receipt-{}", terms.nonce),
                ctx.bind(ToggleReceipt(key), reduce!(toggle_receipt)),
                false,
                true
            )
        ];
        if expanded {
            children.extend(widgets![
                if terms.stake_origin.is_some() {
                    super::screen::empty()
                } else {
                    TermLine(
                        "recipient",
                        format!(
                            "{} · {}",
                            amount(entry.receipt.recipient_amount),
                            terms.recipient
                        ),
                    )
                    .into()
                },
                if let Some(staked) = entry.receipt.staked {
                    TermLine(
                        "position",
                        format!("{} xGNS", human_units(staked, terms.output_decimals)),
                    )
                } else {
                    TermLine("kept", amount(entry.receipt.signer_amount))
                },
                if let Some(source) = &terms.stake_origin {
                    TermLine("source_receipt", source.clone())
                } else {
                    TermLine("minimum", amount(terms.minimum_output))
                },
                TermLine("signer", terms.signer.clone()),
                TermLine("receipt_id", wrappable(&terms.nonce)),
                super::remainder::ReceiptRemainder(
                    terms.clone(),
                    entry.receipt.clone(),
                    entry.hash.clone()
                )
            ]);
            if let Some(hash) = entry.hash {
                children.push(TermLine("hash", hash).into());
            }
        }
        Container::new(Column {
            gap: Some(theme.spacing.s),
            children,
            ..Default::default()
        })
        .bg(theme.colors.surface)
        .border(theme.colors.border, 1.0)
        .border_radius(theme.radii.medium)
        .padding_all(theme.spacing.m)
        .into()
    }
}

pub(super) fn short_address(value: &str) -> String {
    if let (Some(head), Some(tail)) = (value.get(..9), value.get(value.len().saturating_sub(5)..)) {
        format!("{head}…{tail}")
    } else {
        value.to_owned()
    }
}
