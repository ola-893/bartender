use base64::{engine::general_purpose::STANDARD, Engine};
use ed25519_dalek::{Signature, VerifyingKey};
use reqwest::{Client, Url};
use serde_json::{json, Value};
use std::time::Duration;

use crate::networks::{Asset, Network, SOLANA_DEVNET_RPC};
use crate::solana::{
    address, require_devnet, signature, Balance, Pending, PrepareRequest, Receipt, Review, Status,
    SubmitRequest,
};

const COMPUTE_BUDGET: &str = "ComputeBudget111111111111111111111111111111";
const TRANSFER_COMPUTE_LIMIT: u32 = 20_000;

#[derive(Clone)]
pub struct SolanaPack {
    rpc: Client,
    endpoint: Url,
}

impl SolanaPack {
    pub fn from_env() -> anyhow::Result<Self> {
        let url =
            std::env::var("BARTENDER_SOLANA_RPC").unwrap_or_else(|_| SOLANA_DEVNET_RPC.into());
        let endpoint = Url::parse(&url)?;
        anyhow::ensure!(
            endpoint.scheme() == "https"
                && endpoint.host_str().is_some()
                && endpoint.username().is_empty()
                && endpoint.password().is_none()
                && endpoint.fragment().is_none(),
            "BARTENDER_SOLANA_RPC must be an HTTPS Solana Devnet endpoint."
        );
        Ok(Self {
            rpc: Client::builder()
                .timeout(Duration::from_secs(15))
                .redirect(reqwest::redirect::Policy::none())
                .build()?,
            endpoint,
        })
    }

    async fn call(&self, method: &str, params: Value) -> Result<Value, String> {
        let response = self
            .rpc
            .post(self.endpoint.clone())
            .json(&json!({"jsonrpc":"2.0","id":1,"method":method,"params":params}))
            .send()
            .await
            .map_err(|_| "Cannot reach the Solana Devnet RPC.".to_owned())?;
        let status = response.status();
        if !status.is_success() {
            return Err(format!("Solana Devnet RPC returned HTTP {status}. Retry or check your configured endpoint."));
        }
        let value: Value = response
            .json()
            .await
            .map_err(|_| "Solana Devnet RPC returned invalid JSON.")?;
        if let Some(error) = value.get("error") {
            let message = error["message"].as_str().unwrap_or("Unknown RPC error");
            return Err(format!(
                "Solana {method}: {}",
                message.chars().take(300).collect::<String>()
            ));
        }
        value
            .get("result")
            .cloned()
            .ok_or_else(|| format!("Solana {method} omitted its result."))
    }

    async fn check_network(&self) -> Result<(), String> {
        let genesis = self.call("getGenesisHash", json!([])).await?;
        require_devnet(genesis.as_str().unwrap_or_default())
    }

    async fn lamports(&self, owner: &str) -> Result<u64, String> {
        self.call("getBalance", json!([owner, {"commitment":"confirmed"}]))
            .await?["value"]
            .as_u64()
            .ok_or_else(|| "Solana omitted the account balance.".into())
    }

    pub async fn balance(&self, address_value: String) -> Result<Balance, String> {
        address(&address_value)?;
        self.check_network().await?;
        Ok(Balance {
            network: Network::SolanaDevnet,
            asset: Asset::Sol,
            lamports: self.lamports(&address_value).await?,
            address: address_value,
        })
    }

    pub async fn prepare(&self, request: PrepareRequest) -> Result<Review, String> {
        request.intent.validate(&request.signer)?;
        self.check_network().await?;
        let latest = self
            .call("getLatestBlockhash", json!([{"commitment":"confirmed"}]))
            .await?;
        let blockhash = latest["value"]["blockhash"]
            .as_str()
            .ok_or("Solana omitted the recent blockhash.")?;
        let height = latest["value"]["lastValidBlockHeight"]
            .as_u64()
            .ok_or("Solana omitted the blockhash expiry.")?;
        let mut review = Review {
            intent: request.intent,
            signer: request.signer,
            fee_lamports: 0,
            blockhash: blockhash.into(),
            last_valid_block_height: height,
            transaction: Vec::new(),
        };
        let message = message(&review, true)?;
        review.transaction = unsigned(&message);
        let (fee, balance) = tokio::try_join!(self.fee(&message), self.lamports(&review.signer))?;
        ensure_balance(&review, balance, fee)?;
        review.fee_lamports = fee;
        let result = self
            .call(
                "simulateTransaction",
                json!([
                    STANDARD.encode(&review.transaction),
                    {"encoding":"base64","commitment":"confirmed","sigVerify":false}
                ]),
            )
            .await?;
        if !result["value"]["err"].is_null() {
            return Err(format!(
                "Devnet rejected the transfer simulation: {}.",
                result["value"]["err"]
            ));
        }
        Ok(review)
    }

    async fn fee(&self, message: &[u8]) -> Result<u64, String> {
        self.call(
            "getFeeForMessage",
            json!([STANDARD.encode(message), {"commitment":"confirmed"}]),
        )
        .await?["value"]
            .as_u64()
            .ok_or_else(|| "The transaction expired. Get a fresh review before signing.".into())
    }

    pub async fn check(&self, review: &Review) -> Result<(), String> {
        let message = reviewed_message(review)?;
        self.check_network().await?;
        let (fee, balance) = tokio::try_join!(self.fee(&message), self.lamports(&review.signer))?;
        if fee != review.fee_lamports {
            return Err("The Solana fee changed. Get a fresh review before signing.".into());
        }
        ensure_balance(review, balance, fee)
    }

    pub async fn submit(&self, request: SubmitRequest) -> Result<(), String> {
        let signed = verify_signed(&request.pending, &request.signed_transaction)?;
        self.check_network().await?;
        let result = self.call("sendTransaction", json!([
            STANDARD.encode(signed),
            {"encoding":"base64","skipPreflight":false,"preflightCommitment":"confirmed","maxRetries":3}
        ])).await?;
        if result.as_str() != Some(&request.pending.signature) {
            return Err("The Devnet RPC returned an unexpected signature. Check the Chalkboard for confirmation.".into());
        }
        Ok(())
    }

    pub async fn status(&self, pending: &Pending) -> Result<Status, String> {
        let message = reviewed_message(&pending.review)?;
        let signature_bytes = signature(&pending.signature)?;
        self.check_network().await?;
        let observation = self
            .call(
                "getSignatureStatuses",
                json!([[pending.signature], {"searchTransactionHistory":true}]),
            )
            .await?;
        let entry = observation
            .pointer("/value/0")
            .ok_or("Solana omitted the signature status.")?;
        if entry.is_null() {
            let height = self
                .call("getBlockHeight", json!([{"commitment":"finalized"}]))
                .await?
                .as_u64()
                .ok_or("Solana omitted the finalized block height.")?;
            return Ok(if height > pending.review.last_valid_block_height {
                Status::Expired
            } else {
                Status::Pending
            });
        }
        if !matches!(
            entry["confirmationStatus"].as_str(),
            Some("confirmed" | "finalized")
        ) {
            return Ok(Status::Pending);
        }
        if !entry["err"].is_null() {
            return Ok(Status::Failed);
        }
        let tx = self.call("getTransaction", json!([
            pending.signature, {"encoding":"base64","commitment":"confirmed","maxSupportedTransactionVersion":0}
        ])).await?;
        if tx.is_null() {
            return Ok(Status::Pending);
        }
        let mut expected = vec![1];
        expected.extend_from_slice(&signature_bytes);
        expected.extend_from_slice(&message);
        confirm_receipt(pending, &tx, &expected).map(Status::Confirmed)
    }
}

fn ensure_balance(review: &Review, balance: u64, fee: u64) -> Result<(), String> {
    if review
        .intent
        .lamports
        .checked_add(fee)
        .is_none_or(|total| total > balance)
    {
        return Err(format!("Insufficient Devnet SOL. The transfer and fee require {} lamports, and this wallet has {balance}.",
            u128::from(review.intent.lamports) + u128::from(fee)));
    }
    Ok(())
}

fn confirm_receipt(pending: &Pending, tx: &Value, expected: &[u8]) -> Result<Receipt, String> {
    let review = &pending.review;
    let meta = tx["meta"]
        .as_object()
        .ok_or("Devnet omitted the transaction metadata.")?;
    let bytes = tx
        .pointer("/transaction/0")
        .and_then(Value::as_str)
        .and_then(|raw| STANDARD.decode(raw).ok())
        .ok_or("Devnet omitted the transaction bytes.")?;
    let before = tx
        .pointer("/meta/preBalances/1")
        .and_then(Value::as_u64)
        .ok_or("Devnet omitted the recipient’s previous balance.")?;
    let after = tx
        .pointer("/meta/postBalances/1")
        .and_then(Value::as_u64)
        .ok_or("Devnet omitted the recipient’s new balance.")?;
    let fee = tx
        .pointer("/meta/fee")
        .and_then(Value::as_u64)
        .ok_or("Devnet omitted the fee.")?;
    if bytes != expected
        || meta.get("err") != Some(&Value::Null)
        || after.checked_sub(before) != Some(review.intent.lamports)
        || fee != review.fee_lamports
    {
        return Err(
            "The Devnet receipt does not match the reviewed SOL transfer and credit.".into(),
        );
    }
    Ok(Receipt {
        intent: review.intent.clone(),
        signer: review.signer.clone(),
        signature: pending.signature.clone(),
        slot: tx["slot"]
            .as_u64()
            .ok_or("Devnet omitted the confirmed slot.")?,
        fee_lamports: fee,
        recipient_before: before,
        recipient_after: after,
    })
}

// Set an explicit zero compute-unit price so Phantom preserves the reviewed
// fee. The compute limit is sufficient for a native transfer.
// All short-vector lengths in these legacy messages fit in one byte.
fn message(review: &Review, with_compute_budget: bool) -> Result<Vec<u8>, String> {
    review.intent.validate(&review.signer)?;
    let (readonly_accounts, accounts, instructions) = if with_compute_budget {
        (2, 4, 3)
    } else {
        (1, 3, 1)
    };
    let mut bytes = vec![1, 0, readonly_accounts, accounts];
    bytes.extend_from_slice(&address(&review.signer)?);
    bytes.extend_from_slice(&address(&review.intent.recipient)?);
    bytes.extend_from_slice(&[0; 32]);
    if with_compute_budget {
        bytes.extend_from_slice(&address(COMPUTE_BUDGET)?);
    }
    bytes.extend_from_slice(&address(&review.blockhash)?);
    bytes.push(instructions);
    if with_compute_budget {
        // Discriminator 3 is SetComputeUnitPrice, followed by u64 micro-lamports.
        bytes.extend_from_slice(&[3, 0, 9, 3]);
        bytes.extend_from_slice(&0u64.to_le_bytes());
        // Program slot 3, no accounts, five data bytes. Discriminator 2 is SetComputeUnitLimit.
        bytes.extend_from_slice(&[3, 0, 5, 2]);
        bytes.extend_from_slice(&TRANSFER_COMPUTE_LIMIT.to_le_bytes());
    }
    // System Program slot 2, account slots 0/1, twelve data bytes.
    bytes.extend_from_slice(&[2, 2, 0, 1, 12]);
    bytes.extend_from_slice(&2u32.to_le_bytes()); // SystemInstruction::Transfer
    bytes.extend_from_slice(&review.intent.lamports.to_le_bytes());
    Ok(bytes)
}

fn unsigned(message: &[u8]) -> Vec<u8> {
    let mut transaction = vec![0; 65];
    transaction[0] = 1;
    transaction.extend_from_slice(message);
    transaction
}

fn reviewed_message(review: &Review) -> Result<Vec<u8>, String> {
    // Existing Chalkboard entries can still reference pre-budget messages.
    for with_compute_budget in [true, false] {
        let message = message(review, with_compute_budget)?;
        if review.transaction == unsigned(&message) {
            return Ok(message);
        }
    }
    Err("The transaction bytes no longer match the review.".into())
}

fn verify_signed<'a>(pending: &Pending, signed: &'a [u8]) -> Result<&'a [u8], String> {
    let message = reviewed_message(&pending.review)?;
    let signature = signature(&pending.signature)?;
    if signed.first() != Some(&1)
        || signed.get(1..65) != Some(signature.as_slice())
        || signed.get(65..) != Some(message.as_slice())
    {
        return Err("The wallet changed the reviewed transfer. Request a new review.".into());
    }
    let signer = VerifyingKey::from_bytes(&address(&pending.review.signer)?)
        .map_err(|_| "The wallet returned an invalid Solana signing key.")?;
    signer
        .verify_strict(&message, &Signature::from_bytes(&signature))
        .map_err(|_| "Phantom did not sign with the reviewed wallet.")?;
    Ok(signed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::networks::SOLANA_DEVNET_GENESIS;
    use crate::solana::SendIntent;
    use axum::{routing::post, Json, Router};
    use ed25519_dalek::{Signer, SigningKey};
    use std::sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    };

    fn signed_transfer() -> (Pending, Vec<u8>) {
        let key = SigningKey::from_bytes(&[11; 32]);
        let mut review = Review {
            intent: SendIntent {
                network: Network::SolanaDevnet,
                asset: Asset::Sol,
                lamports: 10_000_000,
                recipient: bs58::encode([27u8; 32]).into_string(),
            },
            signer: bs58::encode(key.verifying_key().as_bytes()).into_string(),
            fee_lamports: 5_000,
            blockhash: bs58::encode([38u8; 32]).into_string(),
            last_valid_block_height: 12345,
            transaction: Vec::new(),
        };
        let message = message(&review, true).unwrap();
        review.transaction = unsigned(&message);
        let signature = key.sign(&message).to_bytes();
        let mut signed = review.transaction.clone();
        signed[1..65].copy_from_slice(&signature);
        (
            Pending {
                review,
                signature: bs58::encode(signature).into_string(),
            },
            signed,
        )
    }

    async fn rpc_fixture(
        handler: impl Fn(Value) -> Value + Send + Sync + 'static,
    ) -> (SolanaPack, tokio::task::JoinHandle<()>) {
        let handler = Arc::new(handler);
        let router = Router::new().route(
            "/",
            post(move |Json(request): Json<Value>| {
                let result = handler(request);
                async move { Json(json!({"jsonrpc":"2.0","id":1,"result":result})) }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = Url::parse(&format!("http://{}", listener.local_addr().unwrap())).unwrap();
        let server = tokio::spawn(async move {
            axum::serve(listener, router).await.unwrap();
        });
        (
            SolanaPack {
                rpc: Client::new(),
                endpoint,
            },
            server,
        )
    }

    #[tokio::test]
    async fn wrong_network_stops_review_submission_and_tracking_before_other_rpc_calls() {
        let (pack, server) = rpc_fixture(|request| {
            assert_eq!(request["method"], "getGenesisHash");
            json!("mainnet-or-other-cluster")
        })
        .await;
        let (pending, signed_transaction) = signed_transfer();
        let review = &pending.review;
        let prepared = pack
            .prepare(PrepareRequest {
                intent: review.intent.clone(),
                signer: review.signer.clone(),
            })
            .await
            .unwrap_err();
        assert!(prepared.contains("Wrong Solana network"));
        assert!(pack
            .check(review)
            .await
            .unwrap_err()
            .contains("Wrong Solana network"));
        assert!(pack
            .status(&pending)
            .await
            .unwrap_err()
            .contains("Wrong Solana network"));
        assert!(pack
            .submit(SubmitRequest {
                pending,
                signed_transaction
            })
            .await
            .unwrap_err()
            .contains("Wrong Solana network"));
        server.abort();
    }

    #[test]
    fn reviewed_transfer_sets_zero_priority_price_and_rejects_a_wallet_fee_change() {
        let (pending, signed) = signed_transfer();
        let header_len = 4;
        let accounts_and_blockhash_len = 5 * 32;
        let instructions = 65 + header_len + accounts_and_blockhash_len;
        // Three instructions. The first sets a zero price on the Compute Budget program.
        assert_eq!(
            &signed[instructions..instructions + 13],
            &[3, 3, 0, 9, 3, 0, 0, 0, 0, 0, 0, 0, 0]
        );

        let mut changed = signed;
        changed[instructions + 5] = 1;
        assert!(verify_signed(&pending, &changed).is_err());
    }

    #[tokio::test]
    async fn reload_can_confirm_the_saved_signature_without_submitting_again() {
        let (pending, signed) = signed_transfer();
        assert!(verify_signed(&pending, &signed).is_ok());
        let mut altered = signed.clone();
        *altered.last_mut().unwrap() ^= 1;
        assert!(verify_signed(&pending, &altered).is_err());

        let landed = Arc::new(AtomicBool::new(false));
        let handler_landed = landed.clone();
        let expected_signature = pending.signature.clone();
        let (pack, server) = rpc_fixture(move |request| {
            let visible = handler_landed.load(Ordering::Relaxed);
            match request["method"].as_str().unwrap() {
                "getGenesisHash" => json!(SOLANA_DEVNET_GENESIS),
                "getSignatureStatuses" => {
                    assert_eq!(request["params"][0][0], expected_signature);
                    if visible {
                        json!({"value":[{"confirmationStatus":"confirmed","err":null}]})
                    } else {
                        json!({"value":[null]})
                    }
                }
                "getBlockHeight" => json!(12000),
                "getTransaction" => json!({
                    "slot":5555,
                    "meta":{"err":null,"fee":5000,"preBalances":[12_000_000,123,1],"postBalances":[1_995_000,10_000_123,1]},
                    "transaction":[STANDARD.encode(&signed), "base64"]
                }),
                other => panic!("Tracking called {other} unexpectedly"),
            }
        }).await;
        assert!(matches!(
            pack.status(&pending).await.unwrap(),
            Status::Pending
        ));
        let saved = serde_json::to_string(&pending).unwrap();
        let reloaded = serde_json::from_str::<Pending>(&saved).unwrap();
        landed.store(true, Ordering::Relaxed);
        let Status::Confirmed(receipt) = pack.status(&reloaded).await.unwrap() else {
            panic!("The tracked receipt did not confirm");
        };
        assert_eq!(
            receipt.recipient_after - receipt.recipient_before,
            10_000_000
        );
        assert_eq!(receipt.intent.network, Network::SolanaDevnet);
        assert_eq!(receipt.signature, pending.signature);
        server.abort();
    }

    #[tokio::test]
    async fn signature_absent_after_finalized_expiry_is_terminal() {
        let (pack, server) = rpc_fixture(|request| match request["method"].as_str().unwrap() {
            "getGenesisHash" => json!(SOLANA_DEVNET_GENESIS),
            "getSignatureStatuses" => json!({"value":[null]}),
            "getBlockHeight" => json!(12346),
            other => panic!("Unexpected method {other}"),
        })
        .await;
        assert!(matches!(
            pack.status(&signed_transfer().0).await.unwrap(),
            Status::Expired
        ));
        server.abort();
    }
}
