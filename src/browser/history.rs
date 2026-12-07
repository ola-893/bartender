use crate::intent::{Receipt, Terms};
use serde::{Deserialize, Serialize};

const PREFIX: &str = "bartender.receipt.v1/";

#[derive(Clone, Debug, Deserialize, Serialize)]
pub(super) struct Entry {
    pub terms: Terms,
    pub receipt: Receipt,
    pub observed_at: u64,
    pub hash: Option<String>,
}

impl Entry {
    pub fn key(&self) -> String {
        format!(
            "{PREFIX}{}/{}/{}/{}",
            self.terms.chain, self.terms.realm, self.terms.signer, self.terms.nonce
        )
    }
}

pub(super) fn storage() -> Result<web_sys::Storage, String> {
    web_sys::window()
        .and_then(|window| window.local_storage().ok().flatten())
        .ok_or_else(|| {
            "Browser storage is unavailable. Settled orders can still be read from the chain."
                .to_owned()
        })
}

pub(super) fn load() -> Result<Vec<Entry>, String> {
    let storage = storage()?;
    let mut entries = Vec::new();
    let count = storage
        .length()
        .map_err(|_| "Could not read browser storage.")?;
    for index in 0..count {
        let key = storage
            .key(index)
            .map_err(|_| "Could not read the Chalkboard.")?;
        let Some(key) = key.filter(|key| key.starts_with(PREFIX)) else {
            continue;
        };
        let value = storage
            .get_item(&key)
            .map_err(|_| "Could not read a saved receipt.")?;
        if let Some(entry) = value
            .and_then(|value| serde_json::from_str::<Entry>(&value).ok())
            .filter(|entry| entry.key() == key)
        {
            entries.push(entry);
        }
    }
    sort(&mut entries);
    Ok(entries)
}

pub(super) fn save(entry: &Entry) -> Result<(), String> {
    let json = serde_json::to_string(entry).map_err(|_| "Could not encode the settled order.")?;
    storage()?.set_item(&entry.key(), &json).map_err(|_| {
        "This order settled, but the browser could not save it to the Chalkboard.".into()
    })
}

pub(super) fn sort(entries: &mut [Entry]) {
    entries.sort_by(|a, b| {
        b.observed_at
            .cmp(&a.observed_at)
            .then_with(|| b.terms.nonce.cmp(&a.terms.nonce))
    });
}
