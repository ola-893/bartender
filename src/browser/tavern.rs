use super::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(super) enum Page {
    #[default]
    Order,
    Chalkboard,
    Cellar,
}

impl Page {
    pub fn path(self) -> &'static str {
        match self {
            Self::Order => "/",
            Self::Chalkboard => "/chalkboard",
            Self::Cellar => "/cellar",
        }
    }
}

#[derive(Debug, Default)]
pub(super) enum Read<T> {
    #[default]
    Idle,
    Loading,
    Ready(T),
    Failed(String),
}

pub(super) fn signer(state: &AppState) -> Option<String> {
    if state.cli_mode {
        let address = state.cli_address.trim();
        crate::intent::valid_address(address).then(|| address.to_owned())
    } else {
        state
            .account
            .as_ref()
            .map(|account| account.address.clone())
    }
}

#[fission_reducer(Go)]
pub(super) fn go(state: &mut AppState, page: Page, ctx: &mut ReducerContext<AppState>) {
    ctx.effects.navigate(page.path());
    match page {
        Page::Order => state.quote_after_connect = false,
        Page::Chalkboard => {
            ctx.effects
                .app(LOAD_HISTORY, ())
                .on_ok(HistoryLoaded.into())
                .on_err(HistoryFailed.into());
        }
        Page::Cellar => {
            load_balances(state, ctx);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(super) enum Prompt {
    Small,
    Split,
    Half,
}

#[fission_reducer(ChoosePrompt)]
pub(super) fn choose_prompt(state: &mut AppState, prompt: Prompt) {
    if !matches!(state.stage, Stage::Draft) {
        return;
    }
    let Some(market) = &state.market else { return };
    let (input, share, minimum) = match prompt {
        Prompt::Small => (1, 10, 1),
        Prompt::Split => (10, 20, 24),
        Prompt::Half => (10, 50, 20),
    };
    let token = &market.symbol;
    state.text = format!("Barter {input} testnet GNOT for {token}. Send {share}% of the output to [recipient g1 address] and keep the rest. Minimum output: {minimum} {token}.");
    state.error = None;
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(super) enum LedgerFilter {
    #[default]
    Barters,
    Payments,
}

#[fission_reducer(FilterLedger)]
pub(super) fn filter_ledger(state: &mut AppState, filter: LedgerFilter) {
    state.filter = filter;
    state.expanded_receipt = None;
}

#[fission_reducer(ToggleReceipt)]
pub(super) fn toggle_receipt(state: &mut AppState, key: String) {
    state.expanded_receipt = (state.expanded_receipt.as_ref() != Some(&key)).then_some(key);
}

#[fission_reducer(HistoryLoaded)]
pub(super) fn history_loaded(state: &mut AppState, ctx: &mut ReducerContext<AppState>) {
    if let Some(entries) = ctx.input.job_ok(LOAD_HISTORY) {
        for entry in entries {
            if !state
                .history
                .iter()
                .any(|current| current.key() == entry.key())
            {
                state.history.push(entry);
            }
        }
        history::sort(&mut state.history);
        state.history_error = None;
    }
}

#[fission_reducer(HistoryFailed)]
pub(super) fn history_failed(state: &mut AppState, ctx: &mut ReducerContext<AppState>) {
    state.history_error = ctx.input.job_err(LOAD_HISTORY);
}

#[fission_reducer(HistorySaveFailed)]
pub(super) fn history_save_failed(state: &mut AppState, ctx: &mut ReducerContext<AppState>) {
    state.history_error = ctx.input.job_err(SAVE_HISTORY);
}

#[fission_reducer(CheckKeg)]
pub(super) fn check_keg(state: &mut AppState, ctx: &mut ReducerContext<AppState>) {
    if matches!(state.keg, Read::Loading) {
        return;
    }
    state.keg = Read::Loading;
    ctx.effects
        .app(KEG, ())
        .on_ok(KegLoaded.into())
        .on_err(KegFailed.into());
}

#[fission_reducer(KegLoaded)]
pub(super) fn keg_loaded(state: &mut AppState, ctx: &mut ReducerContext<AppState>) {
    if let Some(quote) = ctx.input.job_ok(KEG) {
        if state
            .market
            .as_ref()
            .is_some_and(|market| market.chain == quote.chain)
        {
            state.keg = Read::Ready(quote);
        } else {
            state.keg = Read::Failed("The keg quote belongs to a different network.".into());
        }
    }
}

#[fission_reducer(KegFailed)]
pub(super) fn keg_failed(state: &mut AppState, ctx: &mut ReducerContext<AppState>) {
    if let Some(error) = ctx.input.job_err(KEG) {
        state.keg = Read::Failed(error);
    }
}

pub(super) fn load_balances(state: &mut AppState, ctx: &mut ReducerContext<AppState>) {
    let Some(address) = signer(state) else { return };
    if state.balance_address.as_deref() == Some(&address) && matches!(state.balances, Read::Loading)
    {
        return;
    }
    state.balance_address = Some(address.clone());
    state.balance_request += 1;
    state.balances = Read::Loading;
    ctx.effects
        .app(BALANCES, (state.balance_request, address))
        .on_ok(BalancesLoaded.into());
}

#[fission_reducer(CheckBalances)]
pub(super) fn check_balances(state: &mut AppState, ctx: &mut ReducerContext<AppState>) {
    load_balances(state, ctx);
}

#[fission_reducer(BalancesLoaded)]
pub(super) fn balances_loaded(state: &mut AppState, ctx: &mut ReducerContext<AppState>) {
    let Some((request, address, result)) = ctx.input.job_ok(BALANCES) else {
        return;
    };
    if state.balance_request != request || state.balance_address.as_deref() != Some(&address) {
        return;
    }
    state.balances = match result {
        Ok(balances)
            if balances.address == address
                && state
                    .market
                    .as_ref()
                    .is_some_and(|market| market.chain == balances.chain) =>
        {
            Read::Ready(balances)
        }
        Ok(_) => {
            Read::Failed("The node returned balances for a different wallet or network.".into())
        }
        Err(error) => Read::Failed(error),
    };
}
