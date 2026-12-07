use super::screen::{action, empty, signer_field, tr, wallet_actions, TermLine, DISPLAY_FAMILY};
use super::tavern::{
    check_balances, check_keg, go, signer, CheckBalances, CheckKeg, Go, Page, Read,
};
use super::*;
use crate::intent::{human_units, INPUT_DECIMALS};

pub(super) struct Cellar;

impl From<Cellar> for Widget {
    fn from(_: Cellar) -> Self {
        let (ctx, view) = fission::build::current::<AppState>();
        let state = view.state();
        let theme = &view.env().theme.tokens;
        let wallet = signer(state);
        let mut children = widgets![Text::new(tr("nav_cellar"))
            .size(theme.typography.heading1_size)
            .family(DISPLAY_FAMILY)
            .color(theme.colors.heading)];
        children.push(
            Text::new(tr(
                if state
                    .market
                    .as_ref()
                    .is_some_and(|market| market.chain == crate::intent::LOCAL)
                {
                    "gno_local_title"
                } else {
                    "gno_onyx_title"
                },
            ))
            .family(DISPLAY_FAMILY)
            .size(theme.typography.heading_size)
            .color(theme.colors.heading)
            .into(),
        );
        if let Some(error) = &state.error {
            children.push(Text::new(error.clone()).color(theme.colors.warning).into());
        }
        if state.cli_mode {
            children.push(signer_field());
            children.push(action(
                "use_adena",
                "wallet-mode",
                ctx.bind(SelectCli, reduce!(select_cli)),
                state.connecting,
                true,
            ));
        } else if let Some(account) = &state.account {
            children.push(TermLine("signer", account.address.clone()).into());
        } else {
            children.push(wallet_actions());
        }
        if wallet.is_some() {
            let mut buttons = widgets![action(
                "check_balances",
                "check-balances",
                ctx.bind(CheckBalances, reduce!(check_balances)),
                state.balance_address == wallet && matches!(state.balances, Read::Loading),
                true,
            )];
            if matches!(state.stage, Stage::Draft) && !state.text.trim().is_empty() {
                buttons.push(action(
                    "return_to_order",
                    "resume-order",
                    ctx.bind(Go(Page::Order), reduce!(go)),
                    false,
                    false,
                ));
            }
            children.push(
                Row {
                    gap: Some(theme.spacing.s),
                    wrap: fission::op::FlexWrap::Wrap,
                    children: buttons,
                    ..Default::default()
                }
                .into(),
            );
        }
        let balances = match (&state.balances, state.market.as_ref()) {
            (Read::Ready(balances), Some(market))
                if wallet.as_deref() == Some(balances.address.as_str()) =>
            {
                Column {
                    gap: Some(theme.spacing.m),
                    children: widgets![
                        Text::new(tr("stashes"))
                            .family(DISPLAY_FAMILY)
                            .size(theme.typography.heading_size)
                            .color(theme.colors.heading),
                        Row {
                            gap: Some(theme.spacing.l),
                            wrap: fission::op::FlexWrap::Wrap,
                            children: widgets![
                                TermLine(
                                    "native_gnot",
                                    format!("{} GNOT", human_units(balances.gnot, INPUT_DECIMALS))
                                ),
                                TermLine(
                                    "wrapped_gnot",
                                    format!(
                                        "{} wGNOT",
                                        human_units(balances.wrapped, INPUT_DECIMALS)
                                    )
                                ),
                                TermLine(
                                    "output_balance",
                                    format!(
                                        "{} {}",
                                        human_units(balances.output, market.decimals),
                                        market.symbol
                                    )
                                )
                            ],
                            ..Default::default()
                        }
                    ],
                    ..Default::default()
                }
                .into()
            }
            (Read::Loading, _) if state.balance_address == wallet => {
                Text::new(tr("checking_balances"))
                    .color(theme.colors.text_secondary)
                    .into()
            }
            (Read::Failed(error), _) if state.balance_address == wallet => {
                Text::new(error.clone()).color(theme.colors.warning).into()
            }
            _ => empty(),
        };
        children.push(balances);
        children.push(super::solana_ui::SolCellar.into());
        Container::new(Column {
            gap: Some(theme.spacing.m),
            children,
            ..Default::default()
        })
        .bg(theme.colors.surface)
        .border(theme.colors.border, 1.0)
        .border_radius(theme.radii.large)
        .padding_all(theme.spacing.l)
        .into()
    }
}

pub(super) struct Keg;

impl From<Keg> for Widget {
    fn from(_: Keg) -> Self {
        let (ctx, view) = fission::build::current::<AppState>();
        let state = view.state();
        let theme = &view.env().theme.tokens;
        let mut children = Vec::new();
        match (&state.keg, &state.market) {
            (Read::Ready(quote), Some(market)) => children.push(
                Text::new(format!(
                    "{} GNOT ≈ {} {} · {}",
                    human_units(quote.input, INPUT_DECIMALS),
                    human_units(quote.output, market.decimals),
                    market.symbol,
                    super::screen::translated(
                        view.env(),
                        if quote.chain == crate::intent::ONYX {
                            "gno_onyx_title"
                        } else {
                            "gno_local_title"
                        }
                    )
                ))
                .size(theme.typography.font_size_sm)
                .color(theme.colors.text_primary)
                .into(),
            ),
            (Read::Loading, _) => children.push(
                Text::new(tr("quoting_keg"))
                    .color(theme.colors.text_secondary)
                    .into(),
            ),
            (Read::Failed(error), _) => {
                children.push(Text::new(error.clone()).color(theme.colors.warning).into())
            }
            _ => {}
        }
        children.push(
            Button {
                child: Some(Text::new(tr("check_keg")).into()),
                on_press: Some(ctx.bind(CheckKeg, reduce!(check_keg))),
                disabled: state.market.is_none() || matches!(state.keg, Read::Loading),
                variant: ButtonVariant::Outline,
                size: ComponentSize::Sm,
                ..Default::default()
            }
            .semantics_identifier("bartender.check-keg")
            .into(),
        );
        Row {
            gap: Some(theme.spacing.s),
            align_items: fission::op::AlignItems::Center,
            justify_content: fission::op::JustifyContent::Center,
            wrap: fission::op::FlexWrap::Wrap,
            children,
            ..Default::default()
        }
        .into()
    }
}
