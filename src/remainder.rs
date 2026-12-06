use serde::{Deserialize, Serialize};

use crate::intent::{split, ConfirmRequest, QuoteRequest, Review};
use crate::plan::STAKE_UNIT;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Disposition {
    Keep,
    Stake,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct RemainderRequest {
    pub order: QuoteRequest,
    pub selection: Option<Disposition>,
    pub previous_remainder: Option<u64>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct PlanCost {
    pub network_ugnot: u64,
    pub storage_ugnot: u64,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub enum OptionStatus {
    Eligible(PlanCost),
    Fractional,
    BelowMinimum,
    Unavailable(String),
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct RemainderOptions {
    pub output: u64,
    pub remainder: u64,
    pub keep: OptionStatus,
    pub stake: OptionStatus,
    pub previous_remainder: Option<u64>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub enum RemainderResult {
    Options(RemainderOptions),
    Review(Review),
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct StakeOnlyRequest {
    pub source: ConfirmRequest,
}

pub fn after_payment(output: u64, bps: u64) -> u64 {
    output - split(output, bps)
}

pub fn stake_limit(amount: u64) -> Result<(), OptionStatus> {
    if amount < STAKE_UNIT {
        return Err(OptionStatus::BelowMinimum);
    }
    if amount % STAKE_UNIT != 0 {
        return Err(OptionStatus::Fractional);
    }
    Ok(())
}

/// Recognize a discovery question without interpreting it as consent to stake.
pub fn asks_about_remainder(text: &str) -> bool {
    let text = text.trim().to_ascii_lowercase();
    [
        "what can i do with",
        "what could i do with",
        "what are my options for",
        "what are the options for",
        "remainder options",
    ]
    .iter()
    .any(|prompt| text.contains(prompt))
        && ["rest", "remainder", "left", "proceeds", "options"]
            .iter()
            .any(|term| text.contains(term))
}
