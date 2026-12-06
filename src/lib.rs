#![forbid(unsafe_code)]

pub mod intent;
pub mod models;
pub mod plan;
pub mod remainder;
pub mod workflow;

#[cfg(target_arch = "wasm32")]
mod browser;
#[cfg(not(target_arch = "wasm32"))]
pub mod local;
