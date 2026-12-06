use std::time::Duration;

use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};

use crate::intent::{Review, Terms};
use crate::plan::{STAKER, XGNS};
use crate::remainder::PlanCost;

use super::ChainRpc;

const GUARD_SOURCE: &str = include_str!("../../gno/stake_guard/stake_guard.gno");
const STAKER_IMPLEMENTATION: &str = "gno.land/r/gnoswap/gov/staker/v1";

pub(super) fn require_memo(terms: &Terms, transaction: &Value) -> Result<(), String> {
    let tx = transaction["tx"]
        .as_str()
        .and_then(|encoded| STANDARD.decode(encoded).ok())
        .ok_or("Onyx did not return the committed transaction bytes.")?;
    let memo = terms.wallet_memo();
    // Amino encodes the transaction memo last, as field 4 (a length-delimited string).
    let mut field = vec![0x22, memo.len() as u8];
    field.extend_from_slice(memo.as_bytes());
    if !tx.ends_with(&field) {
        return Err("The transaction memo does not match the reviewed order.".into());
    }
    Ok(())
}

pub(super) async fn require_guard(rpc: &ChainRpc, terms: &Terms) -> Result<(), String> {
    let guard = &terms
        .stake
        .as_ref()
        .ok_or("Missing stake terms.")?
        .guard_realm;
    let files = rpc
        .query("vm/qfile", &format!("{guard}/"))
        .await
        .map_err(|error| {
            format!(
                "The staking guard is unavailable at {guard}. Deploy or enable it on Onyx. {error}"
            )
        })?;
    let mut files: Vec<_> = files.split_whitespace().collect();
    files.sort_unstable();
    if files != ["gnomod.toml", "stake_guard.gno"] {
        return Err("The deployed staking guard contains unexpected files.".into());
    }
    let source = rpc
        .query("vm/qfile", &format!("{guard}/stake_guard.gno"))
        .await?;
    if source.trim()
        != GUARD_SOURCE
            .replace(crate::intent::LOCAL_REALM, &terms.realm)
            .trim()
    {
        return Err("The deployed staking guard differs from this checkout.".into());
    }
    Ok(())
}

pub(super) async fn simulate(rpc: &ChainRpc, review: &Review) -> Result<PlanCost, String> {
    let mut tx = review.unsigned_amino();
    // The public Onyx simulation checks a conventional MsgCall batch with a
    // placeholder signature. This file cannot authorize a broadcast.
    tx["signatures"] = json!([{"pub_key": null, "signature": ""}]);
    let file = std::env::temp_dir().join(format!("bartender-sim-{}.json", uuid::Uuid::new_v4()));
    std::fs::write(&file, tx.to_string()).map_err(|_| "Cannot prepare the unsigned simulation.")?;
    let binary = std::env::var_os("GNOKEY").unwrap_or_else(|| "gnokey".into());
    let mut command = tokio::process::Command::new(binary);
    command
        .kill_on_drop(true)
        .args(["broadcast", "-dry-run", "-remote", rpc.origin()])
        .arg(&file);
    let output = tokio::time::timeout(Duration::from_secs(25), command.output()).await;
    let _ = std::fs::remove_file(file);
    let output = output
        .map_err(|_| "Onyx simulation timed out.")?
        .map_err(|_| "Install gnokey or set GNOKEY to simulate staking before review.")?;
    let text = String::from_utf8_lossy(&output.stdout);
    if !output.status.success() || !text.lines().any(|line| line.trim() == "OK!") {
        let error = String::from_utf8_lossy(&output.stderr);
        let mut lines = error.lines().chain(text.lines()).map(str::trim);
        let detail = lines
            .clone()
            .find_map(|line| line.strip_prefix("Data: "))
            .or_else(|| lines.find(|line| !line.is_empty()))
            .unwrap_or_default();
        return Err(format!(
            "Onyx rejected the staking simulation. {}",
            detail.chars().take(360).collect::<String>()
        ));
    }
    let events: Value = text
        .lines()
        .find_map(|line| line.strip_prefix("EVENTS:"))
        .and_then(|events| serde_json::from_str(events.trim()).ok())
        .ok_or("The Onyx simulation omitted settlement events.")?;
    verify_events(&review.terms, &events)?;
    let storage = text
        .lines()
        .find_map(|line| line.strip_prefix("STORAGE FEE:"));
    let storage_ugnot = match storage {
        Some(line) => line
            .trim()
            .strip_suffix("ugnot")
            .and_then(|n| n.parse().ok())
            .ok_or("Onyx returned an unreadable storage deposit."),
        None => Ok(0),
    }?;
    let network_ugnot = text
        .lines()
        .find_map(|line| {
            line.split_once("gas fee: ")?
                .1
                .split_once("ugnot")?
                .0
                .parse()
                .ok()
        })
        .unwrap_or(review.estimated_fee_ugnot);
    Ok(PlanCost {
        network_ugnot,
        storage_ugnot,
    })
}

pub(super) fn verify_events(terms: &Terms, events: &Value) -> Result<(), String> {
    let events = events
        .as_array()
        .ok_or("Onyx did not report staking events.")?;
    let find_after = |start: usize, path: &str, kind: &str, attributes: &[(&str, &str)]| {
        events
            .iter()
            .enumerate()
            .skip(start)
            .find(|(_, event)| {
                event["type"] == kind
                    && event["pkg_path"] == path
                    && event["attrs"].as_array().is_some_and(|attrs| {
                        attributes.iter().all(|(key, value)| {
                            attrs
                                .iter()
                                .any(|attr| attr["key"] == *key && attr["value"] == *value)
                        })
                    })
            })
            .map(|(index, _)| index + 1)
    };
    let signer = terms.signer.as_str();
    let nonce = terms.nonce.as_str();
    let swap = if terms.stake_origin.is_none() {
        find_after(
            0,
            &terms.realm,
            "BartenderSettled",
            &[("signer", signer), ("nonce", nonce)],
        )
        .ok_or("The transaction did not record the reviewed swap and split.")?
    } else {
        0
    };
    let Some(stake) = &terms.stake else {
        return Ok(());
    };
    let amount = stake.amount.to_string();
    let guard = if terms.stake_origin.is_none() {
        find_after(
            swap,
            &stake.guard_realm,
            "BartenderStakeChecked",
            &[("signer", signer), ("nonce", nonce), ("amount", &amount)],
        )
        .ok_or("The transaction did not check the actual stake remainder.")?
    } else {
        0
    };
    let xgns = format!("{XGNS}.xGNS.0000000");
    let Some(minted) = find_after(
        guard,
        "gno.land/p/nt/grc20/v0",
        "Transfer",
        &[
            ("token", &xgns),
            ("from", ""),
            ("to", signer),
            ("value", &amount),
        ],
    ) else {
        return Err("The transaction did not mint the reviewed xGNS to the signer.".into());
    };
    if find_after(
        minted,
        STAKER_IMPLEMENTATION,
        "Delegate",
        &[("from", signer), ("to", signer), ("amount", &amount)],
    )
    .is_none()
        && find_after(
            minted,
            STAKER,
            "Delegate",
            &[("from", signer), ("to", signer), ("amount", &amount)],
        )
        .is_none()
    {
        return Err("The transaction did not record the reviewed self-delegation.".into());
    }
    Ok(())
}
