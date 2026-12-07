use crate::exploration::{Capabilities, ExploreAnswer, ExploreRequest, PoolLookup, Topic};
use crate::networks::{Network, NATIVE_NETWORKS};
use crate::questions::{quote_input, QuoteInput};

use super::{Inference, SwapPack};

pub async fn explore(
    pack: &SwapPack,
    inference: &Inference,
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
    let (topic, model_unavailable) = if input.topic == Topic::Help {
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
    Ok(ExploreAnswer {
        topic,
        capabilities,
        pool,
        model_unavailable,
        solana_context: input.solana_context,
    })
}
