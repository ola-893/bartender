use serde::{Deserialize, Serialize};

use crate::intent::units;
use crate::models::ModelSelection;
use crate::networks::{Asset, Network, SOLANA_DEVNET_GENESIS};

pub const SOL_DECIMALS: u32 = 9;

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct InterpretSol {
    pub turns: Vec<String>,
    pub model: Option<ModelSelection>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModelDraft {
    pub amount: Option<String>,
    pub recipient: Option<String>,
    pub unsupported: Option<String>,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub enum Clarify {
    Amount,
    Recipient,
    Unsupported,
    Network,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub enum InterpretedSol {
    Clarify(Clarify),
    Send(SendIntent),
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct SendIntent {
    pub network: Network,
    pub asset: Asset,
    pub lamports: u64,
    pub recipient: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct PrepareRequest {
    pub intent: SendIntent,
    pub signer: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Review {
    pub intent: SendIntent,
    pub signer: String,
    pub fee_lamports: u64,
    pub blockhash: String,
    pub last_valid_block_height: u64,
    pub transaction: Vec<u8>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Pending {
    pub review: Review,
    pub signature: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct SubmitRequest {
    pub pending: Pending,
    pub signed_transaction: Vec<u8>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Balance {
    pub network: Network,
    pub asset: Asset,
    pub address: String,
    pub lamports: u64,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Receipt {
    pub intent: SendIntent,
    pub signer: String,
    pub signature: String,
    pub slot: u64,
    pub fee_lamports: u64,
    pub recipient_before: u64,
    pub recipient_after: u64,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub enum Status {
    #[default]
    Pending,
    Confirmed(Receipt),
    Failed,
    Expired,
}

impl Status {
    pub fn terminal(&self) -> bool {
        !matches!(self, Self::Pending)
    }
}

impl Receipt {
    pub fn explorer(&self) -> String {
        format!(
            "https://explorer.solana.com/tx/{}?cluster=devnet",
            self.signature
        )
    }
}

pub fn address(value: &str) -> Result<[u8; 32], String> {
    if !(32..=44).contains(&value.len()) {
        return Err("Enter a valid Solana base58 address.".into());
    }
    let mut bytes = [0; 32];
    match bs58::decode(value).onto(&mut bytes) {
        Ok(32) => Ok(bytes),
        _ => Err("Enter a valid Solana base58 address.".into()),
    }
}

pub fn signature(value: &str) -> Result<[u8; 64], String> {
    if !(64..=88).contains(&value.len()) {
        return Err("Solana returned an invalid signature.".into());
    }
    let mut bytes = [0; 64];
    match bs58::decode(value).onto(&mut bytes) {
        Ok(64) => Ok(bytes),
        _ => Err("Solana returned an invalid signature.".into()),
    }
}

pub fn require_devnet(genesis: &str) -> Result<(), String> {
    if genesis == SOLANA_DEVNET_GENESIS {
        Ok(())
    } else {
        Err("Wrong Solana network. Bartender requires Solana Devnet.".into())
    }
}

pub fn mentions_sol(text: &str) -> bool {
    words(text).any(|word| word.eq_ignore_ascii_case("sol") || word.eq_ignore_ascii_case("solana"))
}

fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
}

pub fn supports_network(text: &str) -> bool {
    !words(text).any(|word| {
        matches!(
            word.to_ascii_lowercase().as_str(),
            "mainnet" | "testnet" | "onyx" | "atomone" | "ethereum"
        )
    })
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn draft_choices(turns: &[String]) -> (Vec<Option<String>>, Vec<Option<String>>) {
    // Bound even a small model to literal evidence. In particular it cannot
    // invent a long address when the user has said only “this address”.
    let mut amounts: Vec<_> = turns
        .iter()
        .filter_map(|turn| amount_evidence(turn).flatten())
        .map(|amount| Some(crate::intent::human_units(amount, SOL_DECIMALS)))
        .collect();
    let mut recipients: Vec<_> = turns
        .iter()
        .flat_map(|turn| words(turn))
        .filter(|word| address(word).is_ok())
        .map(|word| Some(word.to_owned()))
        .collect();
    for choices in [&mut amounts, &mut recipients] {
        choices.sort_unstable();
        choices.dedup();
        choices.push(None);
    }
    (amounts, recipients)
}

pub fn resolve(turns: &[String], model: ModelDraft) -> InterpretedSol {
    use Clarify::*;
    let text = turns.join("\n");
    if !supports_network(&text) {
        return InterpretedSol::Clarify(Network);
    }
    if model
        .unsupported
        .as_deref()
        .is_some_and(|reason| !reason.trim().is_empty())
        || words(&text).any(|word| {
            matches!(
                word.to_ascii_lowercase().as_str(),
                "swap"
                    | "bridge"
                    | "barter"
                    | "stake"
                    | "unstake"
                    | "split"
                    | "gnot"
                    | "gns"
                    | "usdc"
                    | "percent"
            )
        })
        || text.contains('%')
        || !words(&text).any(|word| {
            matches!(
                word.to_ascii_lowercase().as_str(),
                "send" | "transfer" | "pay" | "envía" | "enviar" | "transfiere" | "transferir"
            )
        })
    {
        return InterpretedSol::Clarify(Unsupported);
    }
    let amount = turns.iter().rev().find_map(|turn| amount_evidence(turn));
    let Some(Some(lamports)) = amount else {
        return InterpretedSol::Clarify(Amount);
    };
    if lamports == 0
        || model
            .amount
            .as_deref()
            .and_then(|raw| units(raw, SOL_DECIMALS).ok())
            != Some(lamports)
    {
        return InterpretedSol::Clarify(Amount);
    }
    let explicit = turns.iter().rev().find_map(|turn| {
        let recipients: Vec<_> = words(turn).filter(|word| address(word).is_ok()).collect();
        match recipients.as_slice() {
            [] if names_destination(turn) => Some(None),
            [] => None,
            [literal] => Some(Some(*literal)),
            _ => Some(None),
        }
    });
    let Some(Some(recipient)) = explicit else {
        return InterpretedSol::Clarify(Recipient);
    };
    // A bare address reply is already explicit evidence and small models can truncate it.
    let bare_reply = turns.last().is_some_and(|turn| turn.trim() == recipient);
    if !bare_reply && model.recipient.as_deref() != Some(recipient) {
        return InterpretedSol::Clarify(Recipient);
    }
    InterpretedSol::Send(SendIntent {
        network: crate::networks::Network::SolanaDevnet,
        asset: Asset::Sol,
        lamports,
        recipient: recipient.into(),
    })
}

fn names_destination(turn: &str) -> bool {
    // An explicit destination without a valid key supersedes older recipients.
    if corrects_destination(turn) {
        return true;
    }
    let lower = turn.to_ascii_lowercase();
    let mut tokens = words(&lower).skip_while(|word| *word == "please");
    matches!(tokens.next(), Some("send" | "transfer" | "pay")) && tokens.any(|word| word == "to")
}

pub(crate) fn corrects_destination(turn: &str) -> bool {
    let lower = turn.trim().to_ascii_lowercase();
    let tokens: Vec<_> = words(&lower).collect();
    let tokens = tokens.strip_prefix(&["please"]).unwrap_or(&tokens);
    matches!(
        tokens,
        [
            "change" | "set" | "update",
            "the",
            "recipient" | "destination",
            ..
        ] | ["change" | "set" | "update", "recipient" | "destination", ..]
            | ["send" | "transfer", "it", "to", ..]
    ) || lower.starts_with("recipient:")
        || lower.starts_with("destination:")
}

fn amount_evidence(turn: &str) -> Option<Option<u64>> {
    if let Ok(amount) = units(turn.trim(), SOL_DECIMALS) {
        return Some(Some(amount));
    }
    let tokens: Vec<_> = turn
        .split(|c: char| !c.is_alphanumeric() && c != '.' && c != '-' && c != ',')
        .filter(|token| !token.is_empty())
        .collect();
    let mut candidates = tokens.iter().enumerate().filter_map(|(index, token)| {
        if !token.trim_end_matches('.').eq_ignore_ascii_case("sol") {
            return None;
        }
        let before = tokens[..index]
            .iter()
            .rev()
            .find(|word| !word.eq_ignore_ascii_case("devnet"));
        let value = before.filter(|raw| raw.bytes().any(|b| b.is_ascii_digit()))?;
        Some(units(value, SOL_DECIMALS).ok())
    });
    let first = candidates.next()?;
    let numeric_tokens = tokens
        .iter()
        .filter(|token| units(token, SOL_DECIMALS).is_ok())
        .count();
    Some(if candidates.next().is_some() || numeric_tokens > 1 {
        None
    } else {
        first
    })
}

impl SendIntent {
    pub fn validate(&self, signer: &str) -> Result<(), String> {
        if self.network != Network::SolanaDevnet || self.asset != Asset::Sol {
            return Err("Only native SOL on Solana Devnet is supported here.".into());
        }
        if self.lamports == 0 {
            return Err("Enter a positive amount of SOL.".into());
        }
        let recipient = address(&self.recipient)?;
        if recipient == [0; 32] {
            return Err("Choose a Solana recipient wallet address.".into());
        }
        if address(signer)? == recipient {
            return Err("Choose a recipient different from the sending wallet.".into());
        }
        Ok(())
    }
}
