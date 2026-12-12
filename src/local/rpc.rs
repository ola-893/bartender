use base64::{engine::general_purpose::STANDARD, Engine};
use reqwest::{Client, StatusCode, Url};
use serde_json::Value;
use std::time::Duration;

#[derive(Clone)]
pub struct ChainRpc {
    client: Client,
    origin: Url,
    chain: String,
}

impl ChainRpc {
    pub(super) fn origin(&self) -> &str {
        self.origin.as_str()
    }

    pub(super) async fn transaction(&self, hash: &str) -> Result<Value, String> {
        let hash = if hash.len() == 64 && hash.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            hash.to_owned()
        } else {
            let bytes = STANDARD
                .decode(hash)
                .map_err(|_| "Invalid transaction hash.")?;
            if bytes.len() != 32 {
                return Err("Invalid transaction hash.".into());
            }
            bytes.iter().map(|byte| format!("{byte:02x}")).collect()
        };
        self.get("tx", &[("hash", &format!("0x{hash}"))]).await
    }

    pub fn new(origin: &str, chain: String) -> anyhow::Result<Self> {
        let origin = Url::parse(origin)?;
        anyhow::ensure!(
            matches!(origin.scheme(), "http" | "https")
                && origin.host_str().is_some()
                && origin.username().is_empty()
                && origin.password().is_none()
                && origin.query().is_none()
                && origin.fragment().is_none()
                && origin.path() == "/",
            "BARTENDER_RPC must be an HTTP(S) origin"
        );
        Ok(Self {
            origin,
            chain,
            client: Client::builder()
                .timeout(Duration::from_secs(12))
                .redirect(reqwest::redirect::Policy::none())
                .build()?,
        })
    }

    pub async fn require_chain(&self) -> Result<(), String> {
        let value = self.get("status", &[]).await?;
        if value.pointer("/node_info/network").and_then(Value::as_str) != Some(self.chain.as_str())
        {
            return Err(format!(
                "RPC is serving the wrong chain. Expected {}.",
                self.chain
            ));
        }
        Ok(())
    }

    pub async fn query(&self, path: &str, data: &str) -> Result<String, String> {
        let data = data.bytes().fold(String::from("0x"), |mut hex, byte| {
            use std::fmt::Write;
            let _ = write!(hex, "{byte:02x}");
            hex
        });
        let value = self
            .get(
                "abci_query",
                &[("path", &format!("\"{path}\"")), ("data", &data)],
            )
            .await?;
        let envelope = value
            .get("response")
            .ok_or("RPC omitted its query response.")?;
        let response = envelope.get("ResponseBase").unwrap_or(envelope);
        if response.get("Error").is_some_and(|value| !value.is_null())
            || response
                .get("Code")
                .and_then(Value::as_u64)
                .unwrap_or_default()
                != 0
        {
            let log = response
                .get("Log")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let reason = log
                .lines()
                .filter(|line| !line.trim().is_empty() && !line.starts_with("--="))
                .take(2)
                .collect::<Vec<_>>()
                .join(" ");
            return Err(format!(
                "Gno query failed: {path} {}",
                reason.chars().take(240).collect::<String>()
            ));
        }
        let encoded = response
            .get("Data")
            .and_then(Value::as_str)
            .ok_or("RPC returned no query data.")?;
        let bytes = STANDARD
            .decode(encoded)
            .map_err(|_| "RPC returned invalid base64.")?;
        String::from_utf8(bytes).map_err(|_| "RPC returned invalid text.".into())
    }

    pub(super) async fn get(
        &self,
        endpoint: &str,
        params: &[(&str, &str)],
    ) -> Result<Value, String> {
        let url = self
            .origin
            .join(endpoint)
            .map_err(|error| error.to_string())?;
        let request = |seconds| {
            self.client
                .get(url.clone())
                .query(params)
                .timeout(Duration::from_secs(seconds))
                .send()
        };
        // All requests here are reads. Give a transient RPC failure one retry
        // within the previous 12-second request budget.
        let first = request(5).await;
        let retry = match &first {
            Err(error) => error.is_timeout() || error.is_connect(),
            Ok(response) => matches!(
                response.status(),
                StatusCode::BAD_GATEWAY
                    | StatusCode::SERVICE_UNAVAILABLE
                    | StatusCode::GATEWAY_TIMEOUT
            ),
        };
        let response = if retry { request(7).await } else { first }.map_err(|_| {
            format!(
                "Cannot reach Gno RPC at {}. Check the node or BARTENDER_RPC.",
                self.origin
            )
        })?;
        let status = response.status();
        let mut value: Value = response
            .json()
            .await
            .map_err(|_| format!("Gno RPC returned HTTP {status} without JSON."))?;
        if let Some(result) = value.get_mut("result").filter(|result| !result.is_null()) {
            return Ok(result.take());
        }
        if endpoint == "tx"
            && value["error"]["data"].as_str().is_some_and(|data| {
                data.contains("not found") || data.contains("Could not find tx result")
            })
        {
            return Err("Transaction not found.".into());
        }
        Err(format!("Gno RPC rejected the request (HTTP {status})."))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{extract::State, response::IntoResponse, routing::get, Json, Router};
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };

    #[tokio::test]
    async fn retries_a_transient_read_and_checks_the_returned_chain() {
        let hits = Arc::new(AtomicUsize::new(0));
        let app = Router::new()
            .route(
                "/status",
                get(|State(hits): State<Arc<AtomicUsize>>| async move {
                    if hits.fetch_add(1, Ordering::Relaxed) == 0 {
                        return StatusCode::SERVICE_UNAVAILABLE.into_response();
                    }
                    Json(serde_json::json!({ "result": { "node_info": { "network": "onyx-1" } } }))
                        .into_response()
                }),
            )
            .with_state(hits.clone());
        let node = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", node.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(node, app).await.unwrap() });
        let rpc = ChainRpc::new(&origin, "onyx-1".into()).unwrap();
        assert_eq!(rpc.require_chain().await, Ok(()));
        assert_eq!(hits.load(Ordering::Relaxed), 2);
        let wrong_chain = ChainRpc::new(&origin, "another-chain".into()).unwrap();
        assert!(wrong_chain
            .require_chain()
            .await
            .unwrap_err()
            .contains("wrong chain"));
        assert_eq!(hits.load(Ordering::Relaxed), 3);
        server.abort();
    }
}
