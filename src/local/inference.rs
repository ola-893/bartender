use crate::intent::Draft;
use reqwest::{Client, StatusCode, Url};
use serde_json::{json, Value};
use std::time::Duration;

#[derive(Clone)]
pub struct LocalModel {
    client: Client,
    endpoint: Url,
    model: String,
}

impl LocalModel {
    pub fn new(base: &str, model: String) -> anyhow::Result<Self> {
        let url = Url::parse(base)?;
        anyhow::ensure!(
            matches!(url.scheme(), "http" | "https")
                && matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"))
                && url.username().is_empty() && url.password().is_none()
                && url.query().is_none() && url.fragment().is_none(),
            "BARTENDER_MODEL_URL must be a loopback OpenAI-compatible URL, e.g. http://127.0.0.1:11434/v1"
        );
        anyhow::ensure!(
            !model.trim().is_empty(),
            "Set BARTENDER_MODEL to an installed local model"
        );
        Ok(Self {
            client: Client::builder()
                .timeout(Duration::from_secs(120))
                .redirect(reqwest::redirect::Policy::none())
                .no_proxy()
                .build()?,
            endpoint: Url::parse(&format!("{}/chat/completions", base.trim_end_matches('/')))?,
            model,
        })
    }

    pub async fn interpret(&self, text: &str) -> Result<Draft, String> {
        if text.trim().is_empty() || text.len() > 4096 {
            return Err("Describe a swap in 1 to 4096 bytes.".into());
        }
        let fields = [
            "input_token",
            "input_amount",
            "output_token",
            "minimum_output",
            "split_percent",
            "recipient",
            "unsupported",
        ];
        let properties = fields
            .into_iter()
            .map(|field| (field.into(), json!({"type": ["string", "null"]})))
            .collect::<serde_json::Map<String, Value>>();
        let request = json!({
            "model": self.model,
            "temperature": 0,
            "stream": false,
            "max_tokens": 500,
            "messages": [
                {"role":"system", "content": concat!(
                    "Extract terms for one exact-input DeFi swap with one percentage split. Bartender calls swaps barters and pools kegs. ",
                    "Return JSON fields input_token, input_amount, output_token, minimum_output, split_percent, recipient, unsupported. ",
                    "Copy token symbols or full token paths, and the literal g1 recipient if present. ",
                    "Use plain decimal strings for amounts and percentage, e.g. \"10\", \"24\", \"20\". ",
                    "minimum_output is the explicit minimum TOTAL output before splitting. Never infer a minimum from a target or quote. ",
                    "Use null for each missing or ambiguous field. 'this wallet' without a literal address means null. ",
                    "The order may span several lines from the same user. Keep earlier details unless the user explicitly updates them. ",
                    "For an unsupported action or extra condition set unsupported to a short reason, otherwise null. ",
                    "Do not add, normalize, or guess a token, amount, percentage, or address. ",
                    "Example: 'Swap 10 testnet GNOT for Token X. Send 20% to this wallet and keep the rest. Only proceed if at least 24 Token X.' ",
                    "=> {\"input_token\":\"GNOT\",\"input_amount\":\"10\",\"output_token\":\"Token X\",\"minimum_output\":\"24\",\"split_percent\":\"20\",\"recipient\":null,\"unsupported\":null}"
                )},
                {"role":"user","content":text}
            ],
            "response_format": {"type":"json_schema", "json_schema":{
                "name":"draft_swap","strict":true,
                "schema":{"type":"object","properties":properties,"required":fields,"additionalProperties":false}
            }}
        });
        let response = self
            .client
            .post(self.endpoint.clone())
            .json(&request)
            .send()
            .await
            .map_err(|_| {
                format!(
                    "Cannot reach {}. Start your local runner with ollama serve, then retry.",
                    self.endpoint
                )
            })?;
        let status = response.status();
        if !status.is_success() {
            return Err(if status == StatusCode::NOT_FOUND {
                format!("Local model or endpoint not found. Run ollama pull {} and check BARTENDER_MODEL_URL ends in /v1.", self.model)
            } else {
                format!("Local inference returned {status}. Check the runner logs and use a model and endpoint that accept JSON schema responses.")
            });
        }
        let value: Value = response
            .json()
            .await
            .map_err(|_| "The local endpoint did not return a valid OpenAI response.".to_owned())?;
        let content = value.pointer("/choices/0/message/content").and_then(Value::as_str)
            .ok_or("The local model returned no draft. Retry, or select a model with structured output support.")?;
        if content.len() > 8192 {
            return Err("The model returned an oversized draft. Try a shorter request.".into());
        }
        serde_json::from_str(content).map_err(|_| {
            "The local model returned an invalid draft. Rephrase the request or switch to a model with reliable JSON output.".into()
        })
    }
}
