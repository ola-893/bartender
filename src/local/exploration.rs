use crate::exploration::{
    Capabilities, ExploreAnswer, ExploreRequest, PoolLookup, Topic, PRACTICE_INPUT,
};
use crate::market_data::{asks_for_market, assets, has_window, window};
use crate::networks::{Asset, Network, NATIVE_NETWORKS};
use crate::questions::{question, quote_input, QuoteInput};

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
        && input.prior_market_window.is_some()
        && (has_window(&input.question)
            || (!reference_assets.is_empty()
                && input
                    .question
                    .to_lowercase()
                    .trim_start()
                    .starts_with("what about ")));
    if market_follow_up && reference_assets.is_empty() {
        reference_assets = assets(input.previous_question.as_deref().unwrap_or_default());
    }
    let (mut topic, model_unavailable) = if let Some(
        topic @ (Topic::Identity
        | Topic::Greeting
        | Topic::DefiBasics
        | Topic::Networks
        | Topic::Strategies
        | Topic::GettingStarted
        | Topic::Capabilities),
    ) = question(&input.question)
    {
        (topic, false)
    } else if market_follow_up {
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
    let lower = input.question.to_lowercase();
    let incompatible_pool = input.solana_context
        || (market.chain != crate::intent::ONYX && lower.contains("onyx"))
        || lower.split_whitespace().any(|word| {
            matches!(
                word.trim_end_matches(['.', '?']),
                "sui" | "mainnet" | "arbitrum"
            )
        });
    let pool = if matches!(topic, Topic::PoolQuote | Topic::PracticeQuote) {
        let request =
            if topic == Topic::PracticeQuote && crate::dialogue::accepts_offer(&input.question) {
                QuoteInput::Amount(PRACTICE_INPUT)
            } else {
                quote_input(&input.question, &market.symbol)
            };
        match request {
            QuoteInput::NotRequested => {
                topic = Topic::Help;
                None
            }
            QuoteInput::UnsupportedPair => Some(PoolLookup::Unsupported),
            _ if incompatible_pool => Some(PoolLookup::Unsupported),
            QuoteInput::Amount(amount) => Some(match pack.pool_quote(amount).await {
                Ok(quote) => PoolLookup::Quoted(quote),
                Err(_) => PoolLookup::Unavailable,
            }),
            QuoteInput::InvalidAmount => Some(PoolLookup::InvalidAmount),
        }
    } else {
        None
    };
    let mut alternatives = Vec::new();
    if topic == Topic::Compare && !incompatible_pool {
        if let Some([first, second]) = crate::dialogue::comparison_amounts(&input.question) {
            let (first, second) = tokio::join!(pack.pool_quote(first), pack.pool_quote(second));
            alternatives.extend(first.into_iter().chain(second));
        }
    }
    let mut market_references = Vec::new();
    if matches!(topic, Topic::Bitcoin | Topic::MarketReference) || asks_for_market(&input.question)
    {
        let window = if market_follow_up && !has_window(&input.question) {
            input.prior_market_window
        } else {
            window(&input.question)
        };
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
    let fees = topic == Topic::Fees && !input.solana_context;
    let mut answer = ExploreAnswer {
        topic,
        capabilities,
        pool,
        alternatives,
        model_unavailable,
        solana_context: input.solana_context,
        market_references,
        market_goal: None,
        network_fee_ugnot: fees.then_some(market.fee_estimate_ugnot),
        pool_fee_tier: fees.then_some(market.fee_tier),
        concise: true,
        token: if topic == Topic::Token {
            let words: Vec<_> = lower.split(|ch: char| !ch.is_alphanumeric()).collect();
            [
                (Asset::Gnot, "gnot"),
                (Asset::Gns, "gns"),
                (Asset::Sol, "sol"),
            ]
            .into_iter()
            .find(|(_, name)| words.contains(name))
            .map(|(asset, _)| asset)
        } else {
            None
        },
    };
    if !answer.market_references.is_empty()
        || answer.pool.is_some()
        || fees
        || topic == Topic::Compare
    {
        if let Ok(Ok((goal, concise))) = tokio::time::timeout(
            std::time::Duration::from_secs(6),
            inference.exploration_wording(&input.question, &answer, input.model.as_ref()),
        )
        .await
        {
            answer.market_goal = Some(goal);
            answer.concise = concise;
        }
    }
    Ok(answer)
}
