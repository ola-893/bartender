use super::conversation::OrderTurn;
use super::screen::translated;
use super::*;
use crate::exploration::{ExploreAnswer, ExploreRequest, PoolLookup, Topic, PRACTICE_INPUT};
use crate::intent::{human_units, INPUT_DECIMALS};
use crate::market_data::{MarketData, MarketGoal, MarketReference, MarketWindow};

job!(pub(super) ReadExploration, EXPLORE, ExploreRequest, ExploreAnswer);

pub(super) fn ask(state: &mut AppState, topic: Topic, ctx: &mut ReducerContext<AppState>) {
    ask_with_evidence(state, topic, ctx, None);
}

pub(super) fn continue_practice(state: &mut AppState, ctx: &mut ReducerContext<AppState>) -> bool {
    if !crate::dialogue::accepts_offer(&state.text) {
        return false;
    }
    match last_answer(state) {
        Some(answer) if answer.topic == Topic::GettingStarted && !answer.solana_context => {
            ask(state, Topic::PracticeQuote, ctx);
            true
        }
        Some(answer) if answer.topic == Topic::PracticeQuote => draft_practice_swap(state, ctx),
        _ => false,
    }
}

fn last_answer(state: &AppState) -> Option<&ExploreAnswer> {
    let Some(Read::Ready(answer)) = state.conversation.last()?.explanation.as_ref() else {
        return None;
    };
    Some(answer)
}

fn draft_practice_swap(state: &mut AppState, ctx: &mut ReducerContext<AppState>) -> bool {
    let Some((amount, market)) = latest_swap(state).zip(state.market.as_ref()) else {
        return false;
    };
    let input = human_units(amount, INPUT_DECIMALS);
    let order = format!("Swap {input} test GNOT for {}.", market.symbol);
    state.selected_input = Some(amount);
    super::draft_gno_with_evidence(state, ctx, false, Some(order));
    true
}

pub(super) fn ask_with_evidence(
    state: &mut AppState,
    topic: Topic,
    ctx: &mut ReducerContext<AppState>,
    resolved: Option<(String, String)>,
) {
    if state.text.len() > 4096 {
        state.error = Some("Enter a question of up to 4096 bytes.".into());
        return;
    }
    let message = std::mem::take(&mut state.text);
    let (question, evidence) = match resolved {
        Some((question, evidence)) => (question, Some(evidence)),
        None => (message.clone(), None),
    };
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
        .find(|turn| matches!(&turn.explanation, Some(Read::Ready(answer)) if !matches!(answer.topic, Topic::Identity | Topic::Greeting)))
        .map(|turn| turn.message.clone());
    let prior_market_window = state
        .conversation
        .iter()
        .rev()
        .find_map(|turn| {
            let Some(Read::Ready(answer)) = &turn.explanation else {
                return None;
            };
            if answer.pool.is_some() || !answer.alternatives.is_empty() {
                return Some(None);
            }
            let reference = answer.market_references.first()?;
            Some(if reference.today_utc {
                Some(MarketWindow::TodayUtc)
            } else {
                reference.window_minutes.map(MarketWindow::Rolling)
            })
        })
        .flatten();
    let request = ExploreRequest {
        question: question.clone(),
        previous_question,
        topic,
        model: state.model.clone(),
        solana_context,
        prior_market_window,
    };
    let mut turn = OrderTurn::resolved(message, evidence);
    turn.explanation = Some(Read::Loading);
    state.conversation.push(turn);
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
    state.stage = state.paused_review.take().unwrap_or(Stage::Draft);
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
        .map(|data| market_reply(data, env, answer.concise))
        .collect();
    if let Some(text) = protocol_reply(answer, env, market) {
        paragraphs.push(text);
    }
    (!paragraphs.is_empty()).then(|| paragraphs.join("\n\n"))
}

fn market_reply(reference: &MarketReference, env: &Env, concise: bool) -> String {
    let window = if reference.today_utc {
        translated(env, "market_today")
    } else {
        reference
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
            .unwrap_or_default()
    };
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
            translated(
                env,
                if concise || reference.today_utc {
                    "market_live_short"
                } else {
                    "market_live"
                },
            )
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
        Topic::Greeting => "answer_greeting",
        Topic::Identity => "answer_identity",
        Topic::DefiBasics => "answer_defi_basics",
        Topic::Networks if caps.sol_transfers => "answer_networks",
        Topic::Networks => "answer_network_gno",
        Topic::Strategies => {
            return Some(format!(
                "{} {}",
                translated(env, "answer_strategies"),
                gno_capabilities(answer, env, &network)
            ));
        }
        Topic::GettingStarted if answer.solana_context => "answer_getting_started_sol",
        Topic::GettingStarted => {
            return Some(
                translated(env, "answer_getting_started")
                    .replace("{input}", &human_units(PRACTICE_INPUT, INPUT_DECIMALS))
                    .replace("{network}", &network)
                    .replace("{token}", &caps.swap_output),
            );
        }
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
        Topic::Fees => {
            let (Some(fee), Some(pool)) = (answer.network_fee_ugnot, answer.pool_fee_tier) else {
                return Some(translated(env, "answer_fees"));
            };
            return Some(
                translated(
                    env,
                    if answer.concise {
                        "chat_fee_short"
                    } else {
                        "chat_fee"
                    },
                )
                .replace("{fee}", &human_units(fee, INPUT_DECIMALS))
                .replace("{pool}", &human_units(u64::from(pool), 4))
                .replace("{network}", &network),
            );
        }
        Topic::Staking if caps.staking => "answer_staking",
        Topic::Staking => "answer_staking_unavailable",
        Topic::Token => match answer.token {
            Some(crate::networks::Asset::Gnot) => "chat_token_gnot",
            Some(crate::networks::Asset::Gns) => "chat_token_gns",
            Some(crate::networks::Asset::Sol) => "chat_token_sol",
            None => "chat_token_which",
        },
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
        Topic::Compare => {
            let Some(market) = market else {
                return Some(translated(env, "answer_pool_unavailable"));
            };
            if answer.alternatives.len() != 2 {
                return Some(translated(env, "chat_compare_amounts"));
            }
            let rows: Vec<_> = answer
                .alternatives
                .iter()
                .filter(|quote| quote.chain == market.chain)
                .map(|quote| {
                    format!(
                        "{} test GNOT → {} {}",
                        human_units(quote.input, INPUT_DECIMALS),
                        human_units(quote.output, market.decimals),
                        caps.swap_output
                    )
                })
                .collect();
            if rows.len() != 2 {
                return Some(translated(env, "answer_pool_unavailable"));
            }
            return Some(format!(
                "{}\n{}\n{}\n\n{}",
                network,
                rows[0],
                rows[1],
                translated(env, "chat_choose_comparison")
            ));
        }
        Topic::PoolQuote | Topic::PracticeQuote => match &answer.pool {
            Some(PoolLookup::Quoted(quote)) => {
                let market = market.filter(|market| market.chain == quote.chain)?;
                let mut reply = translated(
                    env,
                    if answer.concise || answer.topic == Topic::PracticeQuote {
                        "answer_pool_short"
                    } else {
                        "answer_pool"
                    },
                )
                .replace("{input}", &human_units(quote.input, INPUT_DECIMALS))
                .replace("{output}", &human_units(quote.output, market.decimals))
                .replace("{token}", &caps.swap_output)
                .replace("{network}", &network);
                if answer.topic == Topic::PracticeQuote && caps.swap_orders {
                    reply.push(' ');
                    reply.push_str(&translated(env, "answer_practice_draft"));
                }
                return Some(reply);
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

fn latest_quote_context(state: &AppState) -> Option<&ExploreAnswer> {
    state.conversation.iter().rev().find_map(|turn| {
        let Some(Read::Ready(answer)) = &turn.explanation else {
            return None;
        };
        (answer.pool.is_some()
            || !answer.market_references.is_empty()
            || !answer.alternatives.is_empty())
        .then_some(answer)
    })
}

pub(super) fn latest_swap(state: &AppState) -> Option<u64> {
    let answer = latest_quote_context(state)?;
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
    Some(quote.input)
}

#[fission_reducer(ChooseExploredSwap)]
pub(super) fn choose_swap(state: &mut AppState, label: String, ctx: &mut ReducerContext<AppState>) {
    if !matches!(state.stage, Stage::Draft) || state.connecting || state.solana.connecting {
        return;
    }
    if state.text.trim().is_empty() {
        state.text = label;
    }
    use_quote(state, crate::dialogue::Adjustment::Keep, ctx);
}

pub(super) fn use_quote(
    state: &mut AppState,
    adjustment: crate::dialogue::Adjustment,
    ctx: &mut ReducerContext<AppState>,
) {
    if adjustment == crate::dialogue::Adjustment::Keep
        && last_answer(state).is_some_and(|answer| answer.topic == Topic::PracticeQuote)
        && draft_practice_swap(state, ctx)
    {
        return;
    }
    if let Some(amount) = latest_swap(state) {
        if let Some(input) = adjustment.resolve(amount) {
            super::retire_order(state);
            refresh_selected_swap(state, input, ctx);
        } else {
            conversation::note(state, ctx, "chat_input_amount");
        }
    } else {
        let multiple =
            latest_quote_context(state).is_some_and(|answer| answer.alternatives.len() > 1);
        conversation::note(
            state,
            ctx,
            if multiple {
                "chat_choose_comparison"
            } else {
                "chat_market_action"
            },
        );
    }
}

pub(super) fn use_comparison(
    state: &mut AppState,
    larger: bool,
    ctx: &mut ReducerContext<AppState>,
) {
    let amount = latest_quote_context(state).and_then(|answer| {
        let [first, second] = answer.alternatives.as_slice() else {
            return None;
        };
        let market = state.market.as_ref()?;
        if !answer.capabilities.swap_orders
            || market.realm.is_empty()
            || first.chain != market.chain
            || second.chain != market.chain
            || answer.capabilities.swap_output != market.symbol
        {
            return None;
        }
        Some(if larger {
            first.input.max(second.input)
        } else {
            first.input.min(second.input)
        })
    });
    if let Some(input) = amount {
        super::retire_order(state);
        refresh_selected_swap(state, input, ctx);
    } else {
        conversation::note(state, ctx, "chat_compare_amounts");
    }
}

pub(super) fn refresh_selected_swap(
    state: &mut AppState,
    input: u64,
    ctx: &mut ReducerContext<AppState>,
) {
    let Some(market) = state.market.as_ref() else {
        return;
    };
    let amount = human_units(input, INPUT_DECIMALS);
    let evidence = if state
        .conversation
        .iter()
        .any(|turn| turn.evidence.is_some())
    {
        format!("Input amount: {amount} GNOT.")
    } else {
        format!("Swap {amount} test GNOT for {}.", market.symbol)
    };
    let question = format!("Quote {amount} test GNOT for {}.", market.symbol);
    state.selected_input = Some(input);
    state.pending_quote = state.pending_quote.take().and_then(|mut order| {
        order.draft.input_amount = Some(amount);
        order.request.text.push('\n');
        order.request.text.push_str(&evidence);
        (order.request.text.len() <= 4096 && order.draft.check(&order.request.text, market).is_ok())
            .then_some(order)
    });
    state.paused_review = None;
    ask_with_evidence(state, Topic::PoolQuote, ctx, Some((question, evidence)));
}
