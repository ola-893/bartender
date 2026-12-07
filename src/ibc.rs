use crate::intent::{units, INPUT_DECIMALS};
use bech32::{primitives::decode::CheckedHrpstring, Bech32};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

pub const DENOM: &str = "ugnot";

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Route {
    pub source_chain: String,
    pub destination_chain: String,
    pub source_client: String,
    pub destination_client: String,
    pub core_realm: String,
    pub transfer_realm: String,
}

impl Route {
    pub fn voucher(&self) -> String {
        format!(
            "ibc/{:X}",
            Sha256::digest(format!("transfer/{}/{DENOM}", self.destination_client))
        )
    }
}

pub fn is_transfer_order(text: &str) -> bool {
    let text = text.to_ascii_lowercase();
    let words: Vec<_> = text.split(|c: char| !c.is_alphanumeric()).collect();
    ["gnot", "atomone"].iter().all(|word| words.contains(word))
        && ["send", "envía", "enviar"]
            .iter()
            .any(|word| words.contains(word))
        && !["swap", "cambia", "cambiar"]
            .iter()
            .any(|word| words.contains(word))
}

pub fn order_fields(text: &str) -> (String, String) {
    let cleaned = text.trim_matches(|c: char| c.is_ascii_punctuation() && c != '.');
    let words: Vec<_> = cleaned.split_whitespace().collect();
    let amount = words
        .windows(2)
        .find(|pair| {
            ["gnot", "test", "testnet"]
                .iter()
                .any(|word| pair[1].eq_ignore_ascii_case(word))
                && units(pair[0], INPUT_DECIMALS).is_ok()
        })
        .map(|pair| pair[0].to_owned())
        .unwrap_or_default();
    let recipient = words
        .iter()
        .map(|word| word.trim_matches(|c: char| c.is_ascii_punctuation()))
        .find(|word| valid_recipient(word))
        .unwrap_or_default()
        .to_owned();
    (amount, recipient)
}

pub fn valid_recipient(value: &str) -> bool {
    CheckedHrpstring::new::<Bech32>(value).is_ok_and(|decoded| {
        decoded.hrp().as_str() == "atone"
            && decoded.byte_iter().len() == 20
            && value.bytes().all(|byte| !byte.is_ascii_uppercase())
    })
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct TransferRequest {
    pub signer: String,
    pub recipient: String,
    pub amount: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct TransferReview {
    pub route: Route,
    pub signer: String,
    pub recipient: String,
    pub amount: u64,
    pub packet_timeout: u64,
    pub review_expires: u64,
    pub memo: String,
    pub fee: u64,
    pub gas_wanted: u64,
    pub max_deposit: u64,
    pub storage_deposit: u64,
}

impl TransferReview {
    pub fn wallet_message(&self) -> Value {
        json!({
            "messages": [{"type": "/vm.m_call", "value": {
                "caller": self.signer,
                "send": format!("{}{DENOM}", self.amount),
                "max_deposit": format!("{}{DENOM}", self.max_deposit),
                "pkg_path": self.route.transfer_realm,
                "func": "Transfer",
                "args": [
                    self.route.source_client, self.recipient, DENOM, self.amount.to_string(),
                    self.packet_timeout.to_string(), self.memo,
                ]
            }}],
            "memo": self.memo
        })
    }

    pub fn unsigned_amino(&self) -> Value {
        let wallet = self.wallet_message();
        let mut message = wallet["messages"][0]["value"].clone();
        message["@type"] = json!("/vm.m_call");
        json!({
            "msg": [message],
            "fee": {"gas_wanted": self.gas_wanted.to_string(), "gas_fee": format!("{}{DENOM}", self.fee)},
            "signatures": null,
            "memo": self.memo
        })
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct TrackRequest {
    pub review: TransferReview,
    pub source_hash: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct PacketId {
    pub sequence: u64,
    pub source_height: u64,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub enum TransferState {
    #[default]
    Submitted,
    SourceFailed,
    InFlight,
    AwaitingRefund,
    Arrived {
        destination_hash: String,
        voucher: String,
    },
    Refunded {
        source_settlement_hash: String,
        timeout: bool,
    },
}

impl TransferState {
    pub fn terminal(&self) -> bool {
        matches!(
            self,
            Self::SourceFailed | Self::Arrived { .. } | Self::Refunded { .. }
        )
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct Tracking {
    pub packet: Option<PacketId>,
    pub state: TransferState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}
