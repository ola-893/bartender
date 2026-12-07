use super::conversation::OrderTurn;
use super::screen::translated;
use super::*;
use crate::exploration::{ExploreAnswer, ExploreRequest, PoolLookup, Topic};
use crate::intent::{human_units, INPUT_DECIMALS};

job!(pub(super) ReadExploration, EXPLORE, ExploreRequest, ExploreAnswer);

pub(super) fn ask(state: &mut AppState, topic: Topic, ctx: &mut ReducerContext<AppState>) {
    if state.text.len() > 4096 {
        state.error = Some("Enter a question of up to 4096 bytes.".into());
        return;
    }
    let question = std::mem::take(&mut state.text);
    let names_gno = question
        .to_ascii_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .any(|word| matches!(word, "gno" | "gnoswap" | "onyx" | "gnot" | "gns"));
    let solana_context =
        crate::solana::mentions_sol(&question) || (state.solana.in_conversation && !names_gno);
    let previous_question = state
        .conversation
        .iter()
        .rev()
        .find(|turn| turn.explanation.is_some())
        .map(|turn| turn.message.clone());
    let request = ExploreRequest {
        question: question.clone(),
        previous_question,
        topic,
        model: state.model.clone(),
        solana_context,
    };
    state.conversation.push(OrderTurn {
        message: question,
        evidence: None,
        response: None,
        solana_question: None,
        explanation: Some(Read::Loading),
    });
    state.error = None;
    state.model_menu_open = false;
    state.stage = Stage::Exploring;
    conversation::show_latest(ctx);
    ctx.effects
        .app(EXPLORE, request)
        .on_ok(Explored.into())
        .on_err(ExploreFailed.into());
}

#[fission_reducer(Explored)]
pub(super) fn explored(state: &mut AppState, ctx: &mut ReducerContext<AppState>) {
    if let Some(answer) = ctx.input.job_ok(EXPLORE) {
        finish(state, ctx, Read::Ready(answer));
    }
}

#[fission_reducer(ExploreFailed)]
pub(super) fn explore_failed(state: &mut AppState, ctx: &mut ReducerContext<AppState>) {
    if let Some(error) = ctx.input.job_err(EXPLORE) {
        finish(state, ctx, Read::Failed(error));
    }
}

fn finish(state: &mut AppState, ctx: &mut ReducerContext<AppState>, answer: Read<ExploreAnswer>) {
    if !matches!(state.stage, Stage::Exploring) {
        return;
    }
    if let Some(turn) = state.conversation.last_mut() {
        turn.explanation = Some(answer);
    }
    state.stage = Stage::Draft;
    conversation::show_latest(ctx);
}

fn network_label(env: &Env, chain: &str) -> String {
    translated(
        env,
        if chain == crate::intent::ONYX {
            "gno_onyx_title"
        } else {
            "gno_local_title"
        },
    )
}

pub(super) fn reply(
    answer: &Read<ExploreAnswer>,
    env: &Env,
    market: Option<&Market>,
) -> Option<String> {
    let answer = match answer {
        Read::Ready(answer) => answer,
        Read::Failed(_) => return Some(translated(env, "answer_unavailable")),
        _ => return None,
    };
    let caps = &answer.capabilities;
    let network = network_label(env, &caps.chain);
    if answer.solana_context {
        let key = match answer.topic {
            Topic::Fees => Some("answer_fees_solana"),
            Topic::Capabilities | Topic::Staking | Topic::Slippage | Topic::PoolQuote => {
                Some("answer_cap_solana")
            }
            _ => None,
        };
        if let Some(key) = key {
            return Some(translated(env, key));
        }
    }
    let key = match answer.topic {
        Topic::Bitcoin => "answer_bitcoin",
        Topic::ShortBitcoin => "answer_short_bitcoin",
        Topic::BuyBitcoin => "answer_buy_bitcoin",
        Topic::ReduceExposure => "answer_exposure",
        Topic::Profit => "answer_profit",
        Topic::Slippage => "answer_slippage",
        Topic::Fees => "answer_fees",
        Topic::Staking if caps.staking => "answer_staking",
        Topic::Staking => "answer_staking_unavailable",
        Topic::Help if answer.model_unavailable => "answer_model_unavailable",
        Topic::Help => "answer_help",
        Topic::Capabilities => {
            let mut answer = translated(
                env,
                if caps.swap_orders {
                    "answer_cap_gno"
                } else {
                    "answer_cap_quotes"
                },
            )
            .replace("{network}", &network)
            .replace("{token}", &caps.swap_output);
            if caps.staking {
                answer.push(' ');
                answer.push_str(&translated(env, "answer_cap_stake"));
            }
            if caps.sol_transfers {
                answer.push(' ');
                answer.push_str(&translated(env, "answer_cap_solana"));
            }
            return Some(answer);
        }
        Topic::PoolQuote => match &answer.pool {
            Some(PoolLookup::Quoted(quote)) => {
                let market = market.filter(|market| market.chain == quote.chain)?;
                return Some(
                    translated(env, "answer_pool")
                        .replace("{input}", &human_units(quote.input, INPUT_DECIMALS))
                        .replace("{output}", &human_units(quote.output, market.decimals))
                        .replace("{token}", &caps.swap_output)
                        .replace("{network}", &network),
                );
            }
            Some(PoolLookup::Unsupported) => "answer_pool_unsupported",
            Some(PoolLookup::InvalidAmount) => "answer_pool_amount",
            _ => "answer_pool_unavailable",
        },
    };
    Some(
        translated(env, key)
            .replace("{network}", &network)
            .replace("{token}", &caps.swap_output),
    )
}

pub(super) fn latest_swap(state: &AppState) -> Option<String> {
    let (answer, lookup) = state.conversation.iter().rev().find_map(|turn| {
        let Some(Read::Ready(answer)) = &turn.explanation else {
            return None;
        };
        Some((answer, answer.pool.as_ref()?))
    })?;
    let PoolLookup::Quoted(quote) = lookup else {
        return None;
    };
    let market = state.market.as_ref()?;
    if !answer.capabilities.swap_orders
        || market.realm.is_empty()
        || quote.chain != market.chain
        || answer.capabilities.swap_output != market.symbol
    {
        return None;
    }
    Some(format!(
        "Swap {} test GNOT for {}.",
        human_units(quote.input, INPUT_DECIMALS),
        market.symbol
    ))
}

#[fission_reducer(ChooseExploredSwap)]
pub(super) fn choose_swap(state: &mut AppState, ctx: &mut ReducerContext<AppState>) {
    if !matches!(state.stage, Stage::Draft) || state.connecting || state.solana.connecting {
        return;
    }
    if let Some(order) = latest_swap(state) {
        super::retire_order(state);
        state.text = order;
        super::draft_gno(state, ctx, false);
    } else {
        state.error = Some("Ask for a quote for a supported swap before drafting it.".into());
    }
}
