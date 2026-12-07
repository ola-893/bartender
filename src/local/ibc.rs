use crate::ibc::{
    valid_recipient, PacketId, Route, TrackRequest, Tracking, TransferRequest, TransferReview,
    TransferState, DENOM,
};
use crate::intent::{units, valid_address, INPUT_DECIMALS};
use crate::local::ChainRpc;
use base64::{engine::general_purpose::STANDARD, Engine};
use reqwest::{Client, Url};
use serde::Deserialize;
use serde_json::{json, Value};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const SUCCESS_ACK: &str = "0a117b22726573756c74223a2241513d3d227d";
const ERROR_ACK: &str = "0a204774d4a575993f963b1c06573736617a457abef8589178db8d10c94b4ab511ab";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Config {
    route: Route,
    gno_rpc: String,
    atomone_rpc: String,
    atomone_rest: String,
    gno_indexer: String,
    fee_ugnot: u64,
    gas_wanted: u64,
    max_deposit_ugnot: u64,
}

#[derive(Clone)]
pub struct IbcPack {
    route: Route,
    source: ChainRpc,
    destination: ChainRpc,
    destination_rest: Url,
    indexer: Url,
    client: Client,
    fee: u64,
    gas_wanted: u64,
    max_deposit: u64,
}

impl IbcPack {
    pub fn from_env() -> anyhow::Result<Option<Self>> {
        let Some(path) = std::env::var_os("BARTENDER_IBC_ROUTE") else {
            return Ok(None);
        };
        let config: Config = serde_json::from_slice(&std::fs::read(path)?)?;
        let route = config.route;
        let local = route.source_chain == "dev" && route.destination_chain == "ibctest-1";
        anyhow::ensure!(
            local
                || (route.source_chain == "onyx-1"
                    && route.destination_chain == "atomone-testnet-1"),
            "This IBC pack is restricted to the controlled devnets and Onyx/AtomOne testnets."
        );
        anyhow::ensure!(
            client_id(&route.source_client, "07-tendermint-")
                && client_id(&route.destination_client, "10-gno-"),
            "Configure both exact IBC v2 client IDs."
        );
        anyhow::ensure!(
            route.core_realm.starts_with("gno.land/r/")
                && route.transfer_realm.starts_with("gno.land/r/"),
            "Configure exact Gno IBC realm paths."
        );
        anyhow::ensure!(
            [
                config.fee_ugnot,
                config.gas_wanted,
                config.max_deposit_ugnot
            ]
            .into_iter()
            .all(|amount| (1..=i64::MAX as u64).contains(&amount)),
            "IBC fee, gas, and storage limits must be positive."
        );
        let origin = |raw: &str| -> anyhow::Result<Url> {
            let url = Url::parse(raw)?;
            anyhow::ensure!(
                (local && url.scheme() == "http" && url.host_str() == Some("127.0.0.1"))
                    || (!local && url.scheme() == "https" && url.host_str().is_some()),
                "Use loopback HTTP for the controlled network or HTTPS for the public testnets."
            );
            anyhow::ensure!(
                url.username().is_empty()
                    && url.password().is_none()
                    && url.query().is_none()
                    && url.fragment().is_none(),
                "IBC endpoints may not include credentials, queries, or fragments."
            );
            Ok(url)
        };
        origin(&config.gno_rpc)?;
        origin(&config.atomone_rpc)?;
        Ok(Some(Self {
            source: ChainRpc::new(&config.gno_rpc, route.source_chain.clone())?,
            destination: ChainRpc::new(&config.atomone_rpc, route.destination_chain.clone())?,
            destination_rest: origin(&config.atomone_rest)?,
            indexer: origin(&config.gno_indexer)?,
            client: Client::builder()
                .timeout(Duration::from_secs(12))
                .redirect(reqwest::redirect::Policy::none())
                .build()?,
            route,
            fee: config.fee_ugnot,
            gas_wanted: config.gas_wanted,
            max_deposit: config.max_deposit_ugnot,
        }))
    }

    pub fn route(&self) -> &Route {
        &self.route
    }

    async fn require_chains(&self) -> Result<(), String> {
        tokio::try_join!(
            self.source.require_chain(),
            self.destination.require_chain()
        )?;
        Ok(())
    }

    async fn require_active_route(&self) -> Result<(), String> {
        self.require_chains().await?;
        let render = format!(
            "{}:clients/{}",
            self.route.core_realm, self.route.source_client
        );
        let (source, destination, destination_state, realm, ()) = tokio::try_join!(
            self.source.query("vm/qrender", &render),
            self.destination_client_query("client_status"),
            self.destination_client_query("client_states"),
            self.source
                .query("vm/qpkgmeta_json", &self.route.transfer_realm),
            self.require_destination_counterparty(),
        )?;
        let source: Value =
            serde_json::from_str(&source).map_err(|_| "Gno client status is unreadable.")?;
        let realm: Value =
            serde_json::from_str(&realm).map_err(|_| "Gno transfer realm status is unreadable.")?;
        if source["status"] != "Active"
            || source["client_state"]["chain_id"] != self.route.destination_chain
            || source["counterparty_client_id"] != self.route.destination_client
            || destination["status"] != "Active"
            || destination_state["client_state"]["chain_id"] != self.route.source_chain
            || realm["status"] != "live"
        {
            return Err("The configured IBC pair or transfer realm is unavailable.".into());
        }
        Ok(())
    }

    async fn destination_client_query(&self, query: &str) -> Result<Value, String> {
        let url = self
            .destination_rest
            .join(&format!(
                "/ibc/core/client/v1/{query}/{}",
                self.route.destination_client
            ))
            .map_err(|err| err.to_string())?;
        self.client
            .get(url)
            .send()
            .await
            .map_err(|_| "Cannot reach the AtomOne IBC client endpoint.".to_owned())?
            .error_for_status()
            .map_err(|_| "AtomOne did not return the configured IBC client.".to_owned())?
            .json::<Value>()
            .await
            .map_err(|_| "AtomOne returned unreadable IBC client data.".to_owned())
    }

    async fn require_destination_counterparty(&self) -> Result<(), String> {
        let request = proto_bytes(1, self.route.destination_client.as_bytes());
        let data = request.iter().fold(String::from("0x"), |mut hex, byte| {
            use std::fmt::Write;
            let _ = write!(hex, "{byte:02x}");
            hex
        });
        let reply = self
            .destination
            .get(
                "abci_query",
                &[
                    ("path", "\"/ibc.core.client.v2.Query/CounterpartyInfo\""),
                    ("data", &data),
                ],
            )
            .await?;
        let mut expected = proto_bytes(1, b"main");
        expected.extend(proto_bytes(
            1,
            format!("/pv/vm:{}:", self.route.core_realm).as_bytes(),
        ));
        expected.extend(proto_bytes(2, self.route.source_client.as_bytes()));
        let value = reply["response"]["value"]
            .as_str()
            .and_then(|encoded| STANDARD.decode(encoded).ok());
        if value.as_ref() != Some(&proto_bytes(1, &expected)) {
            return Err("AtomOne's v2 registration does not match the configured Gno client and proof prefix.".into());
        }
        Ok(())
    }

    pub async fn review(&self, request: TransferRequest) -> Result<TransferReview, String> {
        if !valid_address(&request.signer) {
            return Err("Connect Adena or enter the public Gno signing address.".into());
        }
        if !valid_recipient(&request.recipient) {
            return Err("Enter a valid AtomOne recipient address beginning with atone1.".into());
        }
        let amount = units(request.amount.trim(), INPUT_DECIMALS)?;
        if amount == 0 {
            return Err("Enter a positive amount of test GNOT.".into());
        }
        self.require_active_route().await?;
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| "Invalid local clock.")?
            .as_secs();
        let mut review = TransferReview {
            route: self.route.clone(),
            signer: request.signer,
            recipient: request.recipient,
            amount,
            packet_timeout: now + 600,
            review_expires: now + 120,
            memo: format!("bartender-ibc-{}", uuid::Uuid::new_v4().simple()),
            fee: self.fee,
            gas_wanted: self.gas_wanted,
            max_deposit: self.max_deposit,
            storage_deposit: 0,
        };
        review.storage_deposit = self.simulate(&review).await?;
        Ok(review)
    }

    async fn simulate(&self, review: &TransferReview) -> Result<u64, String> {
        let mut tx = review.unsigned_amino();
        tx["signatures"] = json!([{"pub_key": null, "signature": ""}]);
        let path =
            std::env::temp_dir().join(format!("bartender-sim-{}.json", uuid::Uuid::new_v4()));
        std::fs::write(&path, tx.to_string())
            .map_err(|_| "Cannot prepare the transfer simulation.")?;
        let binary = std::env::var_os("GNOKEY").unwrap_or_else(|| "gnokey".into());
        let output = tokio::time::timeout(
            Duration::from_secs(25),
            tokio::process::Command::new(binary)
                .kill_on_drop(true)
                .args([
                    "broadcast",
                    "-dry-run",
                    "-remote",
                    self.source.origin().trim_end_matches('/'),
                ])
                .arg(&path)
                .output(),
        )
        .await;
        let _ = std::fs::remove_file(&path);
        let output = output
            .map_err(|_| "The source transfer simulation timed out.")?
            .map_err(|_| "Install gnokey or set GNOKEY to simulate the transfer.")?;
        let text = String::from_utf8_lossy(&output.stdout);
        if !output.status.success() || !text.lines().any(|line| line.trim() == "OK!") {
            let failure = String::from_utf8_lossy(&output.stderr);
            return Err(format!(
                "Gno rejected the transfer simulation. {}",
                failure.trim().chars().take(320).collect::<String>()
            ));
        }
        let events: Value = text
            .lines()
            .find_map(|line| line.strip_prefix("EVENTS:"))
            .and_then(|raw| serde_json::from_str(raw.trim()).ok())
            .ok_or("Gno simulation omitted the transfer events.")?;
        source_packet(review, &events)?;
        let storage = text
            .lines()
            .find_map(|line| line.strip_prefix("STORAGE FEE:"));
        storage
            .map(|amount| {
                amount
                    .trim()
                    .strip_suffix(DENOM)
                    .and_then(|n| n.parse().ok())
                    .ok_or_else(|| "Gno returned an unreadable storage deposit.".into())
            })
            .unwrap_or(Ok(0))
    }

    pub async fn track(&self, request: TrackRequest) -> Result<Tracking, String> {
        let review = &request.review;
        if review.route != self.route
            || !valid_address(&review.signer)
            || !valid_recipient(&review.recipient)
            || review.amount == 0
        {
            return Err("This order belongs to a different IBC route or has invalid terms.".into());
        }
        self.require_chains().await?;
        let source = match self.source.transaction(&request.source_hash).await {
            Ok(tx) => tx,
            Err(error) if error == "Transaction not found." => return Ok(Tracking::default()),
            Err(error) => return Err(error),
        };
        let result = &source["tx_result"]["ResponseBase"];
        if result.get("Error").is_some_and(|error| !error.is_null()) {
            return Ok(Tracking {
                packet: None,
                state: TransferState::SourceFailed,
                error: None,
            });
        }
        let height =
            as_u64(&source["height"]).ok_or("Source RPC omitted the transaction height.")?;
        let (sequence, encoded) = source_packet(review, &result["Events"])?;
        let packet = PacketId {
            sequence,
            source_height: height,
        };
        let destination = self.destination_credit(review, sequence, &encoded).await;
        let (waiting, destination_error) = match destination {
            Ok(Some(state @ TransferState::Arrived { .. })) => {
                return Ok(Tracking {
                    packet: Some(packet),
                    state,
                    error: None,
                });
            }
            Ok(state) => (state.unwrap_or(TransferState::InFlight), None),
            Err(error) => (TransferState::InFlight, Some(error)),
        };
        let (state, error) = match self.refund(review, &packet, &encoded).await {
            Ok(Some(state)) => (state, None),
            Ok(None) => (waiting, destination_error),
            Err(error) => (waiting, destination_error.or(Some(error))),
        };
        Ok(Tracking {
            packet: Some(packet),
            state,
            error,
        })
    }

    async fn destination_credit(
        &self,
        review: &TransferReview,
        sequence: u64,
        encoded: &str,
    ) -> Result<Option<TransferState>, String> {
        let query = format!("\"write_acknowledgement.packet_dest_client='{}' AND write_acknowledgement.packet_sequence='{}'\"",
            self.route.destination_client, sequence);
        let search = self
            .destination
            .get("tx_search", &[("query", &query), ("per_page", "20")])
            .await?;
        for tx in items(&search["txs"]) {
            if let Some(state) = destination_state(review, tx, sequence, encoded)? {
                return Ok(Some(state));
            }
        }
        Ok(None)
    }

    async fn refund(
        &self,
        review: &TransferReview,
        packet: &PacketId,
        encoded: &str,
    ) -> Result<Option<TransferState>, String> {
        // The indexer locates candidate transactions. Their RPC receipts supply the evidence.
        for (kind, timeout) in [("timeout_packet", true), ("acknowledge_packet", false)] {
            let query = format!(
                r#"{{getTransactions(where:{{block_height:{{gt:{}}},success:{{eq:true}},response:{{events:{{GnoEvent:{{type:{{eq:"{kind}"}}}}}}}}}}){{hash response{{events{{... on GnoEvent{{type pkg_path attrs{{key value}}}}}}}}}}}}"#,
                packet.source_height.saturating_sub(1)
            );
            let hits = self
                .client
                .post(self.indexer.clone())
                .json(&json!({"query":query}))
                .send()
                .await
                .map_err(|_| "Cannot reach the Gno transaction indexer.")?
                .error_for_status()
                .map_err(|_| "The Gno indexer rejected the query.")?
                .json::<Value>()
                .await
                .map_err(|_| "Gno indexer returned invalid data.")?;
            let candidates = hits["data"]
                .get("getTransactions")
                .filter(|_| hits["errors"].is_null())
                .ok_or("Gno indexer could not read transfer outcomes.")?;
            for hit in items(candidates) {
                if !refund_event(review, &hit["response"]["events"], kind, encoded) {
                    continue;
                }
                let hash = hit["hash"]
                    .as_str()
                    .ok_or("Gno indexer omitted the refund transaction hash.")?;
                let tx = self.source.transaction(hash).await?;
                let result = &tx["tx_result"]["ResponseBase"];
                if result["Error"].is_null()
                    && refund_event(review, &result["Events"], kind, encoded)
                    && refund_credit(review, &result["Events"])
                {
                    return Ok(Some(TransferState::Refunded {
                        source_settlement_hash: hash.into(),
                        timeout,
                    }));
                }
            }
        }
        Ok(None)
    }
}

fn client_id(value: &str, prefix: &str) -> bool {
    value
        .strip_prefix(prefix)
        .is_some_and(|suffix| suffix.parse::<u64>().is_ok())
}

// CounterpartyInfo and MerklePrefix use length-delimited protobuf fields.
fn proto_bytes(field: u8, bytes: &[u8]) -> Vec<u8> {
    let mut data = vec![(field << 3) | 2];
    let mut size = bytes.len();
    while size >= 128 {
        data.push((size as u8 & 127) | 128);
        size >>= 7;
    }
    data.push(size as u8);
    data.extend_from_slice(bytes);
    data
}

fn items(value: &Value) -> impl Iterator<Item = &Value> {
    value.as_array().into_iter().flatten()
}

fn as_u64(value: &Value) -> Option<u64> {
    value.as_u64().or_else(|| value.as_str()?.parse().ok())
}

fn attr<'a>(event: &'a Value, key: &str) -> Option<&'a str> {
    items(event.get("attrs").unwrap_or(&event["attributes"]))
        .find(|attr| attr["key"] == key)
        .and_then(|attr| attr["value"].as_str())
}

fn fields(event: &Value, expected: &[(&str, &str)]) -> bool {
    expected
        .iter()
        .all(|(key, value)| attr(event, key) == Some(*value))
}

fn terms_match(review: &TransferReview, event: &Value, recipient: &str) -> bool {
    fields(
        event,
        &[
            ("receiver", recipient),
            ("denom", DENOM),
            ("amount", &review.amount.to_string()),
            ("memo", &review.memo),
        ],
    )
}

fn source_packet(review: &TransferReview, events: &Value) -> Result<(u64, String), String> {
    if !items(events).any(|event| {
        event["type"] == "ibc_transfer"
            && event["pkg_path"] == review.route.transfer_realm
            && attr(event, "sender") == Some(&review.signer)
            && terms_match(review, event, &review.recipient)
    }) {
        return Err("The source transaction does not match this reviewed transfer.".into());
    }
    let matching: Vec<_> = items(events)
        .filter(|event| {
            event["type"] == "send_packet"
                && event["pkg_path"] == review.route.core_realm
                && fields(
                    event,
                    &[
                        ("packet_source_client", &review.route.source_client),
                        ("packet_dest_client", &review.route.destination_client),
                        (
                            "packet_timeout_timestamp",
                            &review.packet_timeout.to_string(),
                        ),
                    ],
                )
        })
        .collect();
    let [event] = matching.as_slice() else {
        return Err(
            "The source transaction did not emit exactly one packet for this route.".into(),
        );
    };
    let sequence: u64 = attr(event, "packet_sequence")
        .and_then(|n| n.parse().ok())
        .filter(|n| *n > 0)
        .ok_or("Source packet sequence is missing.")?;
    let packet = attr(event, "encoded_packet_hex")
        .filter(|encoded| !encoded.is_empty())
        .ok_or("The source transaction omitted the encoded IBC packet.")?;
    Ok((sequence, packet.into()))
}

fn destination_state(
    review: &TransferReview,
    tx: &Value,
    sequence: u64,
    encoded: &str,
) -> Result<Option<TransferState>, String> {
    if as_u64(&tx["tx_result"]["code"]) != Some(0) {
        return Ok(None);
    }
    let events = &tx["tx_result"]["events"];
    let Some(ack) = items(events).find(|event| {
        event["type"] == "write_acknowledgement"
            && fields(
                event,
                &[
                    ("packet_source_client", &review.route.source_client),
                    ("packet_dest_client", &review.route.destination_client),
                    ("packet_sequence", &sequence.to_string()),
                    ("encoded_packet_hex", encoded),
                ],
            )
    }) else {
        return Ok(None);
    };
    if attr(ack, "encoded_acknowledgement_hex") != Some(SUCCESS_ACK) {
        return Ok(
            (attr(ack, "encoded_acknowledgement_hex") == Some(ERROR_ACK))
                .then_some(TransferState::AwaitingRefund),
        );
    }
    let voucher = review.route.voucher();
    let index =
        attr(ack, "msg_index").ok_or("AtomOne omitted the acknowledgement message index.")?;
    let credited = items(events).any(|event| {
        event["type"] == "coin_received"
            && fields(
                event,
                &[
                    ("msg_index", index),
                    ("receiver", &review.recipient),
                    ("amount", &format!("{}{voucher}", review.amount)),
                ],
            )
    });
    let successful = items(events).any(|event| {
        event["type"] == "fungible_token_packet"
            && fields(
                event,
                &[
                    ("msg_index", index),
                    ("sender", &review.signer),
                    ("success", "true"),
                ],
            )
            && terms_match(review, event, &review.recipient)
    });
    if !credited || !successful {
        return Ok(None);
    }
    let destination_hash = tx["hash"]
        .as_str()
        .ok_or("AtomOne omitted the receive transaction hash.")?;
    Ok(Some(TransferState::Arrived {
        destination_hash: destination_hash.into(),
        voucher,
    }))
}

fn refund_event(review: &TransferReview, events: &Value, kind: &str, encoded: &str) -> bool {
    if !items(events).any(|event| {
        event["type"] == kind
            && event["pkg_path"] == review.route.core_realm
            && attr(event, "encoded_packet_hex") == Some(encoded)
    }) {
        return false;
    }
    items(events).any(|event| {
        event["pkg_path"] == review.route.transfer_realm
            && if kind == "timeout_packet" {
                event["type"] == "timeout" && terms_match(review, event, &review.signer)
            } else {
                event["type"] == "fungible_token_packet"
                    && terms_match(review, event, &review.recipient)
                    && attr(event, "sender") == Some(&review.signer)
                    && items(events).any(|error| {
                        error["type"] == "fungible_token_packet"
                            && error["pkg_path"] == review.route.transfer_realm
                            && attr(error, "error").is_some()
                    })
            }
    })
}

fn refund_credit(review: &TransferReview, events: &Value) -> bool {
    let escrow = crate::intent::realm_address(&review.route.transfer_realm);
    let expected = format!("{}{DENOM}", review.amount);
    items(events).any(|event| {
        event["from"] == escrow
            && event["to"] == review.signer
            && (event["coins"] == expected
                || event["coins"].as_array().is_some_and(|coins| {
                    coins.len() == 1
                        && coins[0]["denom"] == DENOM
                        && as_u64(&coins[0]["amount"]) == Some(review.amount)
                }))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn review() -> TransferReview {
        TransferReview {
            route: Route {
                source_chain: "dev".into(),
                destination_chain: "ibctest-1".into(),
                source_client: "07-tendermint-1".into(),
                destination_client: "10-gno-0".into(),
                core_realm: "gno.land/r/aib/ibc/core".into(),
                transfer_realm: "gno.land/r/aib/ibc/apps/transfer".into(),
            },
            signer: "g19rl4cm2hmr8afy4kldpxz3fka4jguq0a0u3773".into(),
            recipient: "atone19rl4cm2hmr8afy4kldpxz3fka4jguq0ajq36fd".into(),
            amount: 42,
            packet_timeout: 1000,
            review_expires: 600,
            memo: "bartender-ibc-proof".into(),
            fee: 1_000_000,
            gas_wanted: 90_000_000,
            max_deposit: 20_000_000,
            storage_deposit: 3_156_300,
        }
    }

    fn event(kind: &str, values: &[(&str, &str)]) -> Value {
        let attributes: Vec<_> = values
            .iter()
            .map(|(key, value)| json!({"key":key,"value":value}))
            .collect();
        json!({"type":kind, "attributes":attributes})
    }

    #[test]
    fn acknowledgement_needs_the_same_packet_and_voucher_credit_in_its_message() {
        let review = review();
        let acknowledgement = event(
            "write_acknowledgement",
            &[
                ("packet_source_client", &review.route.source_client),
                ("packet_dest_client", &review.route.destination_client),
                ("packet_sequence", "1"),
                ("msg_index", "0"),
                ("encoded_packet_hex", "abcd"),
                ("encoded_acknowledgement_hex", SUCCESS_ACK),
            ],
        );
        let result = event(
            "fungible_token_packet",
            &[
                ("msg_index", "0"),
                ("sender", &review.signer),
                ("receiver", &review.recipient),
                ("success", "true"),
                ("denom", DENOM),
                ("amount", "42"),
                ("memo", &review.memo),
            ],
        );
        let mut tx =
            json!({"hash":"atomone-tx","tx_result":{"code":0,"events":[acknowledgement,result]}});
        assert!(destination_state(&review, &tx, 1, "abcd")
            .unwrap()
            .is_none());
        let voucher_amount = format!("42{}", review.route.voucher());
        let events = tx["tx_result"]["events"].as_array_mut().unwrap();
        events.push(event(
            "coin_received",
            &[
                ("msg_index", "1"),
                ("receiver", &review.recipient),
                ("amount", &voucher_amount),
            ],
        ));
        assert!(destination_state(&review, &tx, 1, "abcd")
            .unwrap()
            .is_none());
        tx["tx_result"]["events"][2]["attributes"][0]["value"] = json!("0");
        assert!(destination_state(&review, &tx, 1, "1234")
            .unwrap()
            .is_none());
        assert!(matches!(
            destination_state(&review, &tx, 1, "abcd").unwrap(),
            Some(TransferState::Arrived { .. })
        ));
    }

    #[test]
    fn timeout_evidence_requires_the_exact_native_refund() {
        let review = review();
        let events = json!([
            {"type":"timeout_packet","pkg_path":review.route.core_realm,
                "attrs":[{"key":"encoded_packet_hex","value":"abcd"}]},
            {"type":"timeout","pkg_path":review.route.transfer_realm,"attrs":[
                {"key":"receiver","value":review.signer},{"key":"denom","value":DENOM},
                {"key":"amount","value":"42"},{"key":"memo","value":review.memo}
            ]},
            {"from":crate::intent::realm_address(&review.route.transfer_realm),"to":review.signer,"coins":"42ugnot"}
        ]);
        assert!(refund_event(&review, &events, "timeout_packet", "abcd"));
        assert!(refund_credit(&review, &events));
        assert!(!refund_event(&review, &events, "timeout_packet", "1234"));
        let mut wrong_credit = events;
        wrong_credit[2]["coins"] = json!("41ugnot");
        assert!(!refund_credit(&review, &wrong_credit));
    }
}
