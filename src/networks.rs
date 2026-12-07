use serde::{Deserialize, Serialize};

pub const ONYX_ID: &str = "onyx-1";
pub const SOLANA_DEVNET_ID: &str = "solana:devnet";
pub const SOLANA_DEVNET_RPC: &str = "https://api.devnet.solana.com";
pub const SOLANA_DEVNET_GENESIS: &str = "EtWTRABZaYq6iMfeYKouRu166VU2xqa1wcaWoxPkrZBG";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum Network {
    #[serde(rename = "onyx-1")]
    GnoOnyx,
    #[serde(rename = "solana:devnet")]
    SolanaDevnet,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Asset {
    Gnot,
    Gns,
    Sol,
}

pub const NATIVE_NETWORKS: [Network; 2] = [Network::GnoOnyx, Network::SolanaDevnet];
