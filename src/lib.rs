#![forbid(unsafe_code)]

pub mod dialogue;
pub mod exploration;
pub mod ibc;
pub mod intent;
pub mod market_data;
pub mod models;
pub mod networks;
pub mod plan;
pub mod questions;
pub mod remainder;
pub mod solana;
pub mod workflow;

#[cfg(target_arch = "wasm32")]
mod browser;
#[cfg(not(target_arch = "wasm32"))]
pub mod local;
