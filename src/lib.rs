#![forbid(unsafe_code)]

pub mod intent;
pub mod workflow;

#[cfg(target_arch = "wasm32")]
mod browser;
#[cfg(not(target_arch = "wasm32"))]
pub mod local;
