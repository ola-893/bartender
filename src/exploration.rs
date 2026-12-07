use serde::{Deserialize, Serialize};

use crate::intent::KegQuote;
use crate::market_data::{MarketGoal, MarketReference};
use crate::models::ModelSelection;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Topic {
    Bitcoin,
    MarketReference,
    ShortBitcoin,
    BuyBitcoin,
    ReduceExposure,
    Profit,
    PoolQuote,
    Slippage,
    Fees,
    Staking,
    Capabilities,
    Help,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct ExploreRequest {
    pub question: String,
    pub previous_question: Option<String>,
    pub topic: Topic,
    pub model: Option<ModelSelection>,
    #[serde(default)]
    pub solana_context: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Capabilities {
    pub chain: String,
    pub swap_output: String,
    pub swap_orders: bool,
    pub staking: bool,
    pub sol_transfers: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub enum PoolLookup {
    Quoted(KegQuote),
    Unsupported,
    InvalidAmount,
    Unavailable,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct ExploreAnswer {
    pub topic: Topic,
    pub capabilities: Capabilities,
    pub pool: Option<PoolLookup>,
    pub model_unavailable: bool,
    pub solana_context: bool,
    pub market_references: Vec<MarketReference>,
    pub market_goal: Option<MarketGoal>,
}
