use super::conversation::OrderTurn;
use super::screen::translated;
use super::*;
use crate::exploration::{ExploreAnswer, ExploreRequest, PoolLookup, Topic};
use crate::intent::{human_units, INPUT_DECIMALS};
use crate::market_data::{MarketData, MarketGoal, MarketReference};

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
    let mut paragraphs: Vec<_> = answer
        .market_references
        .iter()
        .map(|data| market_reply(data, env))
        .collect();
    if let Some(text) = protocol_reply(answer, env, market) {
        paragraphs.push(text);
    }
    (!paragraphs.is_empty()).then(|| paragraphs.join("\n\n"))
}

fn market_reply(reference: &MarketReference, env: &Env) -> String {
    let window = reference
        .window_minutes
        .map(|minutes| {
            let (unit, value) = if minutes > 1440 && minutes % 1440 == 0 {
                ("market_days", minutes / 1440)
            } else if minutes % 60 == 0 {
                (
                    if minutes == 60 {
                        "market_hour"
                    } else {
                        "market_hours"
                    },
                    minutes / 60,
                )
            } else {
                (
                    if minutes == 1 {
                        "market_minute"
                    } else {
                        "market_minutes"
                    },
                    minutes,
                )
            };
            translated(env, unit).replace("{count}", &value.to_string())
        })
        .unwrap_or_default();
    let text = match reference.data {
        MarketData::Live {
            price_usd,
            change_percent,
            observed_at_unix,
            candle_minutes,
            ..
        } => {
            let time = js_sys::Date::new(&wasm_bindgen::JsValue::from_f64(
                observed_at_unix as f64 * 1000.0,
            ))
            .to_iso_string()
            .as_string()
            .unwrap_or_default();
            let time = time.replace('T', " ").replace(".000Z", " UTC");
            let movement = match change_percent {
                change if change > 0.0 => "market_up",
                change if change < 0.0 => "market_down",
                _ => "market_flat",
            };
            let magnitude = if change_percent != 0.0 && change_percent.abs() < 0.01 {
                translated(env, "market_below_precision")
            } else {
                format!("{:.2}%", change_percent.abs())
            };
            let movement = translated(env, movement).replace("{change}", &magnitude);
            translated(env, "market_live")
                .replace("{price}", &format!("{price_usd:.2}"))
                .replace("{movement}", &movement)
                .replace("{time}", &time)
                .replace("{interval}", &candle_minutes.to_string())
        }
        MarketData::Stale => translated(env, "market_stale"),
        MarketData::Unavailable => translated(env, "market_unavailable"),
        MarketData::UnsupportedWindow => translated(env, "market_bad_window"),
    };
    text.replace("{pair}", reference.asset.pair())
        .replace("{source}", &reference.source)
        .replace("{window}", &window)
}

fn protocol_reply(answer: &ExploreAnswer, env: &Env, market: Option<&Market>) -> Option<String> {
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
        Topic::MarketReference if !answer.market_references.is_empty() => return None,
        Topic::MarketReference => "market_pick_pair",
        Topic::Bitcoin => {
            let mut parts = vec![
                translated(env, "answer_bitcoin"),
                gno_capabilities(answer, env, &network),
            ];
            parts.push(translated(
                env,
                match answer.market_goal {
                    Some(MarketGoal::FurtherDrop) => "market_follow_short",
                    Some(MarketGoal::BuyDip) => "market_follow_buy",
                    Some(MarketGoal::ReduceExposure) => "market_follow_exposure",
                    _ => "market_follow_goals",
                },
            ));
            return Some(
                parts
                    .join(" ")
                    .replace("{network}", &network)
                    .replace("{token}", &caps.swap_output),
            );
        }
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
            let mut answer = gno_capabilities(answer, env, &network);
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

fn gno_capabilities(answer: &ExploreAnswer, env: &Env, network: &str) -> String {
    let caps = &answer.capabilities;
    let mut answer = translated(
        env,
        if caps.swap_orders {
            "answer_cap_gno"
        } else {
            "answer_cap_quotes"
        },
    )
    .replace("{network}", network)
    .replace("{token}", &caps.swap_output);
    if caps.staking {
        answer.push(' ');
        answer.push_str(&translated(env, "answer_cap_stake"));
    }
    answer
}

pub(super) fn latest_swap(state: &AppState) -> Option<String> {
    let answer = state.conversation.iter().rev().find_map(|turn| {
        let Some(Read::Ready(answer)) = &turn.explanation else {
            return None;
        };
        (answer.pool.is_some() || !answer.market_references.is_empty()).then_some(answer)
    })?;
    let PoolLookup::Quoted(quote) = answer.pool.as_ref()? else {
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
        state.error = Some("Ask for a GnoSwap testnet quote to draft a swap.".into());
    }
}
