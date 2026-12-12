use super::screen::{action, tr, TermLine, DISPLAY_FAMILY};
use super::solana::{
    can_review_expired, connect, edit, refresh, refresh_balance, requote, review_expired, sign,
    ConnectSol, EditSol, LedgerEntry, RefreshSol, RefreshSolBalance, RequoteSol, ReviewExpiredSol,
    SignSol,
};
use super::*;
use crate::intent::human_units;
use crate::solana::{signature, Review, Status, SOL_DECIMALS};
use fission::op::FlexWrap;

fn amount(lamports: u64) -> String {
    format!("{} SOL", human_units(lamports, SOL_DECIMALS))
}

pub(super) struct SolReview(pub Review);

impl From<SolReview> for Widget {
    fn from(panel: SolReview) -> Self {
        let (ctx, view) = fission::build::current::<AppState>();
        let theme = &view.env().theme.tokens;
        let review = panel.0;
        Container::new(Column {
            gap: Some(theme.spacing.m),
            children: widgets![
                Text::new(tr("sol_review_title"))
                    .family(DISPLAY_FAMILY)
                    .size(theme.typography.heading1_size)
                    .color(theme.colors.heading),
                Text::new(tr("solana_devnet"))
                    .color(theme.colors.primary)
                    .weight(600),
                TermLine("signer", review.signer),
                TermLine("sol_recipient", review.intent.recipient),
                TermLine("sol_amount", amount(review.intent.lamports)),
                TermLine("sol_estimated_fee", amount(review.fee_lamports)),
                Row {
                    gap: Some(theme.spacing.s),
                    wrap: FlexWrap::Wrap,
                    children: widgets![
                        action(
                            "sol_sign",
                            "solana-sign",
                            ctx.bind(SignSol, reduce!(sign)),
                            false,
                            false
                        ),
                        action(
                            "sol_requote",
                            "solana-requote",
                            ctx.bind(RequoteSol, reduce!(requote)),
                            false,
                            true
                        ),
                        action(
                            "edit",
                            "solana-edit",
                            ctx.bind(EditSol, reduce!(edit)),
                            false,
                            true
                        ),
                    ],
                    ..Default::default()
                },
            ],
            ..Default::default()
        })
        .bg(theme.colors.surface)
        .border_radius(theme.radii.large)
        .padding_all(theme.spacing.l)
        .into()
    }
}

pub(super) struct SolCellar;

impl From<SolCellar> for Widget {
    fn from(_: SolCellar) -> Self {
        let (ctx, view) = fission::build::current::<AppState>();
        let state = &view.state().solana;
        let theme = &view.env().theme.tokens;
        let mut children = widgets![Text::new(tr("solana_devnet"))
            .family(DISPLAY_FAMILY)
            .size(theme.typography.heading_size)
            .color(theme.colors.heading),];
        if let Some(address) = &state.account {
            children.push(TermLine("signer", address.clone()).into());
            match &state.balance {
                Read::Ready(balance) if &balance.address == address => {
                    children.push(TermLine("sol_balance", amount(balance.lamports)).into());
                }
                Read::Loading => {
                    children.push(
                        Text::new(tr("checking_balances"))
                            .color(theme.colors.text_secondary)
                            .into(),
                    );
                }
                Read::Failed(error) => children.push(
                    Text::new(error.clone())
                        .color(theme.colors.warning)
                        .wrap(true)
                        .into(),
                ),
                _ => {}
            }
        }
        if let Some(error) = &state.wallet_error {
            children.push(
                Text::new(error.clone())
                    .color(theme.colors.warning)
                    .wrap(true)
                    .into(),
            );
        }
        let mut buttons = vec![action(
            if state.account.is_some() {
                "sol_reconnect"
            } else {
                "sol_connect"
            },
            "connect-phantom",
            ctx.bind(ConnectSol, reduce!(connect)),
            state.connecting,
            true,
        )];
        if state.account.is_some() {
            buttons.push(action(
                "check_balances",
                "check-sol-balance",
                ctx.bind(RefreshSolBalance, reduce!(refresh_balance)),
                matches!(state.balance, Read::Loading),
                true,
            ));
        }
        children.push(
            Row {
                gap: Some(theme.spacing.s),
                wrap: FlexWrap::Wrap,
                children: buttons,
                ..Default::default()
            }
            .into(),
        );
        Column {
            gap: Some(theme.spacing.s),
            children,
            ..Default::default()
        }
        .into()
    }
}

pub(super) struct SolLedger;

impl From<SolLedger> for Widget {
    fn from(_: SolLedger) -> Self {
        let (ctx, view) = fission::build::current::<AppState>();
        let theme = &view.env().theme.tokens;
        let state = &view.state().solana;
        let mut children: Vec<Widget> = state
            .entries
            .iter()
            .take(50)
            .cloned()
            .map(|entry| {
                let key = entry.key();
                SolLedgerRow(entry)
                    .into_widget()
                    .id(WidgetId::explicit(&key))
            })
            .collect();
        if let Some(error) = &state.tracking_error {
            children.push(
                Text::new(error.clone())
                    .color(theme.colors.warning)
                    .wrap(true)
                    .into(),
            );
        }
        if state.entries.iter().any(|entry| !entry.status.terminal()) {
            children.push(action(
                "sol_check",
                "solana-check",
                ctx.bind(RefreshSol, reduce!(refresh)),
                state.tracking,
                true,
            ));
        }
        Column {
            gap: Some(theme.spacing.m),
            children,
            ..Default::default()
        }
        .into()
    }
}

struct SolLedgerRow(LedgerEntry);

impl SolLedgerRow {
    fn into_widget(self) -> Widget {
        let (ctx, view) = fission::build::current::<AppState>();
        let theme = &view.env().theme.tokens;
        let entry = self.0;
        let review = &entry.pending.review;
        let label = match &entry.status {
            Status::Pending => "sol_pending",
            Status::Confirmed(_) => "sol_confirmed",
            Status::Failed => "sol_failed",
            Status::Expired => "sol_expired",
        };
        let mut children = widgets![
            Text::new(tr("solana_devnet"))
                .color(theme.colors.text_secondary)
                .size(theme.typography.font_size_xs),
            Text::new(tr(label)).weight(700).color(theme.colors.heading),
        ];
        if can_review_expired(view.state(), &entry) {
            children.push(action(
                "sol_requote",
                &format!("sol-review-expired-{}", entry.pending.signature),
                ctx.bind(
                    ReviewExpiredSol(entry.pending.signature.clone()),
                    reduce!(review_expired),
                ),
                false,
                true,
            ));
        }
        children.extend(widgets![
            TermLine("sol_amount", amount(review.intent.lamports)),
            TermLine("sol_recipient", review.intent.recipient.clone()),
            TermLine("sol_signature", entry.pending.signature.clone()),
        ]);
        if let Some(error) = &entry.submit_error {
            children.push(
                Text::new(error.clone())
                    .color(theme.colors.warning)
                    .wrap(true)
                    .into(),
            );
        }
        if let Status::Confirmed(receipt) = &entry.status {
            children.push(TermLine("sol_fee", amount(receipt.fee_lamports)).into());
            children.push(action(
                "sol_explorer",
                &format!("sol-explorer-{}", receipt.signature),
                ctx.bind(
                    ExploreSol(receipt.signature.clone(), receipt.explorer()),
                    reduce!(explore),
                ),
                false,
                true,
            ));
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

#[fission_reducer(ExploreSol)]
fn explore(_state: &mut AppState, tx: String, url: String) {
    if signature(&tx).is_ok()
        && url == format!("https://explorer.solana.com/tx/{tx}?cluster=devnet")
    {
        if let Some(window) = web_sys::window() {
            let _ =
                window.open_with_url_and_target_and_features(&url, "_blank", "noopener,noreferrer");
        }
    }
}
