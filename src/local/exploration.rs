use crate::exploration::{Capabilities, ExploreAnswer, ExploreRequest, PoolLookup, Topic};
use crate::market_data::{asks_for_market, assets, has_window, window_minutes};
use crate::networks::{Network, NATIVE_NETWORKS};
use crate::questions::{quote_input, QuoteInput};

use super::{market_data::Kraken, Inference, SwapPack};

pub async fn explore(
    pack: &SwapPack,
    inference: &Inference,
    kraken: &Kraken,
    input: ExploreRequest,
) -> Result<ExploreAnswer, String> {
    if input.question.trim().is_empty()
        || input.question.len() > 4096
        || input
            .previous_question
            .as_ref()
            .is_some_and(|question| question.len() > 4096)
    {
        return Err("Enter a question of up to 4096 bytes.".into());
    }
    let market = pack.market();
    let capabilities = Capabilities {
        chain: market.chain.clone(),
        swap_output: market.symbol.clone(),
        swap_orders: !market.realm.is_empty(),
        staking: market.stake_guard.is_some(),
        sol_transfers: NATIVE_NETWORKS.contains(&Network::SolanaDevnet),
    };
    let mut reference_assets = assets(&input.question);
    let market_follow_up = input.topic == Topic::Help
        && reference_assets.is_empty()
        && has_window(&input.question)
        && input
            .previous_question
            .as_deref()
            .is_some_and(asks_for_market);
    if market_follow_up {
        reference_assets = assets(input.previous_question.as_deref().unwrap_or_default());
    }
    let (topic, model_unavailable) = if market_follow_up {
        (Topic::MarketReference, false)
    } else if input.topic == Topic::Help {
        match inference
            .exploration_topic(
                &input.question,
                input.previous_question.as_deref(),
                input.model.as_ref(),
            )
            .await
        {
            Ok(topic) => (topic, false),
            Err(_) => (Topic::Help, true),
        }
    } else {
        (input.topic, false)
    };
    let pool = if topic == Topic::PoolQuote && input.solana_context {
        Some(PoolLookup::Unsupported)
    } else if topic == Topic::PoolQuote {
        Some(match quote_input(&input.question, &market.symbol) {
            QuoteInput::Amount(amount) => match pack.pool_quote(amount).await {
                Ok(quote) => PoolLookup::Quoted(quote),
                Err(_) => PoolLookup::Unavailable,
            },
            QuoteInput::UnsupportedPair => PoolLookup::Unsupported,
            QuoteInput::InvalidAmount => PoolLookup::InvalidAmount,
        })
    } else {
        None
    };
    let mut market_references = Vec::new();
    if matches!(topic, Topic::Bitcoin | Topic::MarketReference) || asks_for_market(&input.question)
    {
        let window = window_minutes(&input.question);
        let mut requests = tokio::task::JoinSet::new();
        for (index, asset) in reference_assets.into_iter().enumerate() {
            let kraken = kraken.clone();
            requests.spawn(async move { (index, kraken.reference(asset, window).await) });
        }
        let mut results = Vec::new();
        while let Some(result) = requests.join_next().await {
            results.push(result.map_err(|_| "Could not finish the market data lookup.")?);
        }
        results.sort_by_key(|(index, _)| *index);
        market_references = results
            .into_iter()
            .map(|(_, reference)| reference)
            .collect();
    }
    let market_goal = if market_references.is_empty() {
        None
    } else {
        tokio::time::timeout(
            std::time::Duration::from_secs(8),
            inference.market_goal(
                &input.question,
                &market_references,
                &capabilities,
                input.model.as_ref(),
            ),
        )
        .await
        .ok()
        .and_then(Result::ok)
    };
    Ok(ExploreAnswer {
        topic,
        capabilities,
        pool,
        model_unavailable,
        solana_context: input.solana_context,
        market_references,
        market_goal,
    })
}
