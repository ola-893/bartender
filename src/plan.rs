use serde::{Deserialize, Serialize};

use crate::intent::Terms;

pub const STAKER: &str = "gno.land/r/gnoswap/gov/staker";
pub const XGNS: &str = "gno.land/r/gnoswap/gov/xgns";
pub const STAKE_UNIT: u64 = 1_000_000;

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct StakeTerms {
    pub guard_realm: String,
    pub amount: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutputRef {
    SwapOutput(usize),
    SendRemainder(usize),
    KeptReceipt,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action<'a> {
    Swap {
        input: &'a str,
        output: &'a str,
        amount: u64,
        minimum: u64,
    },
    Send {
        input: OutputRef,
        bps: u64,
        recipient: &'a str,
    },
    Stake {
        input: OutputRef,
        amount: u64,
        beneficiary: &'a str,
        destination: &'static str,
    },
}

impl Terms {
    pub fn actions(&self) -> Vec<Action<'_>> {
        if self.stake_origin.is_some() {
            return self
                .stake
                .iter()
                .map(|stake| Action::Stake {
                    input: OutputRef::KeptReceipt,
                    amount: stake.amount,
                    beneficiary: &self.signer,
                    destination: STAKER,
                })
                .collect();
        }
        let mut actions = vec![
            Action::Swap {
                input: &self.input_path,
                output: &self.output_path,
                amount: self.input_amount,
                minimum: self.minimum_output,
            },
            Action::Send {
                input: OutputRef::SwapOutput(0),
                bps: self.split_bps,
                recipient: &self.recipient,
            },
        ];
        if let Some(stake) = &self.stake {
            actions.push(Action::Stake {
                input: OutputRef::SendRemainder(1),
                amount: stake.amount,
                beneficiary: &self.signer,
                destination: STAKER,
            });
        }
        actions
    }
}
