use crate::exploration::Topic;
use crate::intent::Draft;
use crate::market_data::MarketGoal;
use crate::models::{ModelCatalog, ModelSelection, ModelSource};
use crate::solana::{self, InterpretSol, InterpretedSol, ModelDraft};
use reqwest::{Client, StatusCode, Url};
use serde::{de::DeserializeOwned, Deserialize};
use serde_json::{json, Value};
use std::time::Duration;

#[derive(Clone)]
pub struct Inference {
    local: Option<Endpoint>,
    default: ModelSelection,
    cloud: Option<Cloud>,
}

#[derive(Clone)]
struct Cloud {
    endpoint: Endpoint,
    configured_models: Option<Vec<String>>,
}

impl Cloud {
    async fn models(&self) -> Option<Vec<String>> {
        match &self.configured_models {
            Some(models) => Some(models.clone()),
            None => self.endpoint.compatible_models().await,
        }
    }
}

#[derive(Clone)]
struct Endpoint {
    client: Client,
    base: Url,
    key: Option<String>,
}

#[derive(Deserialize)]
struct OllamaModel {
    name: String,
    remote_host: Option<String>,
    remote_model: Option<String>,
}

#[derive(Deserialize)]
struct OllamaCatalog {
    models: Vec<OllamaModel>,
}

#[derive(Deserialize)]
struct CompatibleCatalog {
    data: Vec<CompatibleModel>,
}

#[derive(Deserialize)]
struct CompatibleModel {
    id: String,
}

impl Inference {
    pub fn uses_local_default(&self) -> bool {
        self.default.source == ModelSource::Local
    }

    pub async fn default_model_ready(&self) -> bool {
        self.local_models()
            .await
            .is_some_and(|models| models.contains(&self.default.id))
    }

    async fn local_models(&self) -> Option<Vec<String>> {
        self.local.as_ref()?.local_models().await
    }

    pub fn from_env(base: &str, model: String) -> anyhow::Result<Self> {
        let cloud_model = std::env::var("BARTENDER_CLOUD_MODEL")
            .ok()
            .filter(|id| !id.is_empty());
        let cloud = match (
            std::env::var("BARTENDER_CLOUD_MODEL_URL").ok(),
            std::env::var("BARTENDER_CLOUD_API_KEY").ok(),
        ) {
            (Some(url), Some(key)) => {
                let configured_models = std::env::var("BARTENDER_CLOUD_MODELS")
                    .ok()
                    .filter(|names| !names.trim().is_empty())
                    .map(|names| -> anyhow::Result<Vec<String>> {
                        let mut models: Vec<_> =
                            names.split(',').map(str::trim).map(str::to_owned).collect();
                        anyhow::ensure!(
                            models.iter().all(|id| valid_id(id)),
                            "Set BARTENDER_CLOUD_MODELS to comma-separated model IDs"
                        );
                        models.sort();
                        models.dedup();
                        Ok(models)
                    })
                    .transpose()?
                    .or_else(|| cloud_model.clone().map(|id| vec![id]));
                Some(Cloud {
                    endpoint: Endpoint::new(&url, Some(key))?,
                    configured_models,
                })
            }
            _ => None,
        };
        if let Some(id) = cloud_model {
            anyhow::ensure!(
                valid_id(&id),
                "Set BARTENDER_CLOUD_MODEL to a valid model ID"
            );
            let cloud = cloud.ok_or_else(|| {
                anyhow::anyhow!(
                "Set BARTENDER_CLOUD_MODEL_URL and BARTENDER_CLOUD_API_KEY to start in cloud mode"
            )
            })?;
            anyhow::ensure!(
                cloud
                    .configured_models
                    .as_ref()
                    .is_some_and(|models| models.contains(&id)),
                "BARTENDER_CLOUD_MODELS must include BARTENDER_CLOUD_MODEL"
            );
            return Ok(Self {
                local: None,
                default: ModelSelection {
                    source: ModelSource::Cloud,
                    id,
                },
                cloud: Some(cloud),
            });
        }
        anyhow::ensure!(
            valid_local_id(&model),
            "Set BARTENDER_MODEL to an installed local model"
        );
        Ok(Self {
            local: Some(Endpoint::new(base, None)?),
            default: ModelSelection {
                source: ModelSource::Local,
                id: model,
            },
            cloud,
        })
    }

    pub async fn catalog(&self) -> ModelCatalog {
        let (local, cloud) = tokio::join!(self.local_models(), async {
            match &self.cloud {
                Some(cloud) => cloud.models().await.unwrap_or_default(),
                None => Vec::new(),
            }
        });
        let local = local.unwrap_or_default();
        let cloud = cloud.into_iter().filter(|id| !local.contains(id)).collect();
        ModelCatalog {
            default: self.default.clone(),
            local,
            cloud,
        }
    }

    pub async fn interpret(
        &self,
        text: &str,
        model: Option<&ModelSelection>,
    ) -> Result<Draft, String> {
        if text.trim().is_empty() || text.len() > 4096 {
            return Err("Describe a barter in 1 to 4096 bytes.".into());
        }
        let (endpoint, id) = self.select_model(model).await?;
        let mut draft = endpoint.interpret(text, id).await?;
        // Some OpenAI-compatible runners return the string "null" in nullable
        // fields. Treat it as missing before deterministic validation.
        for field in [
            &mut draft.input_token,
            &mut draft.input_amount,
            &mut draft.output_token,
            &mut draft.minimum_output,
            &mut draft.split_percent,
            &mut draft.recipient,
            &mut draft.unsupported,
            &mut draft.stake_remainder,
        ] {
            if field.as_deref() == Some("null") {
                *field = None;
            }
        }
        Ok(draft)
    }

    pub async fn exploration_topic(
        &self,
        question: &str,
        previous_question: Option<&str>,
        model: Option<&ModelSelection>,
    ) -> Result<Topic, String> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Selection {
            topic: Topic,
        }
        let (endpoint, model) = self.select_model(model).await?;
        let prompt =
            json!({"question": question, "previous_question": previous_question}).to_string();
        let schema = json!({
            "name": "choose_exploration_topic", "strict": true,
            "schema": {"type":"object","properties":{"topic":{"enum":[
                "bitcoin","market_reference","short_bitcoin","buy_bitcoin","reduce_exposure","profit",
                "pool_quote","compare","slippage","fees","staking","token","capabilities",
                "greeting","defi_basics","networks","strategies","getting_started","help"
            ]}},"required":["topic"],"additionalProperties":false}
        });
        let selection: Selection = endpoint.structured_draft(
            &prompt, model, schema,
            concat!(
                "Classify the current message for a read-only testnet DeFi assistant. ",
                "Use the previous question only for a clear follow-up. ",
                "Use greeting for small talk, defi_basics for beginner explanations, ",
                "networks for where actions run, strategies for types of trading or earning, ",
                "capabilities for supported actions, and getting_started for a request to try DeFi ",
                "without choosing a specific order. Use pool_quote only for a request for a quote. ",
                "Use help when no topic matches. Do not draft a transaction."
            ),
        ).await?;
        Ok(selection.topic)
    }

    pub async fn exploration_wording(
        &self,
        question: &str,
        answer: &crate::exploration::ExploreAnswer,
        model: Option<&ModelSelection>,
    ) -> Result<(MarketGoal, bool), String> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Selection {
            goal: MarketGoal,
            concise: bool,
        }
        let (endpoint, model) = self.select_model(model).await?;
        let prompt = json!({
            "question": question,
            "verified_results": answer,
        })
        .to_string();
        let schema = json!({
            "name": "choose_reply_wording", "strict": true,
            "schema": {"type":"object","properties":{"goal":{"enum":[
                "further_drop","buy_dip","reduce_exposure","compare","unclear"
            ]},"concise":{"type":"boolean"}},"required":["goal","concise"],"additionalProperties":false}
        });
        let selection: Selection = endpoint.structured_draft(
            &prompt, model, schema,
            "Choose how Bartender should phrase the answer using the provided, verified facts. Use concise for a direct question about price, direction, quotes, or fees. Use explanatory wording when asked how or why. A general request to capitalize is unclear unless the user picks a direction. Choose compare for a price question or a comparison. Market references are read-only USD prices; GnoSwap quotes and fee estimates are testnet data. Return only the requested goal and wording choice."
        ).await?;
        Ok((selection.goal, selection.concise))
    }

    pub async fn interpret_sol(&self, request: InterpretSol) -> Result<InterpretedSol, String> {
        let text = request.turns.join("\n");
        if text.trim().is_empty() || text.len() > 4096 {
            return Err("Describe a SOL transfer in 1 to 4096 bytes.".into());
        }
        if !solana::supports_network(&text) {
            return Ok(InterpretedSol::Clarify(solana::Clarify::Network));
        }
        let (endpoint, id) = self.select_model(request.model.as_ref()).await?;
        let (amounts, recipients) = solana::draft_choices(&request.turns);
        let schema = json!({
            "name": "draft_sol_send",
            "strict": true,
            "schema": {
                "type": "object",
                "properties": {
                    "amount": {"enum": amounts},
                    "recipient": {"enum": recipients},
                    "unsupported": {"enum": [null, "unsupported"]}
                },
                "required": ["amount", "recipient", "unsupported"],
                "additionalProperties": false
            }
        });
        let draft: ModelDraft = endpoint.structured_draft(
            &text, id, schema,
            concat!(
                "Extract one native SOL transfer from the user’s conversation. ",
                "Choose the explicit SOL amount as a decimal string and the literal base58 recipient. ",
                "Set a missing or ambiguous field to null. If a later reply contains only a number or ",
                "only a wallet address, it supplies that field. Keep previous explicit details. ",
                "Use unsupported only for an explicit additional or different action. ",
                "Example: 'Send 0.01 devnet SOL to this address' -> ",
                "{\"amount\":\"0.01\",\"recipient\":null,\"unsupported\":null}.",
            ),
        ).await?;
        Ok(solana::resolve(&request.turns, draft))
    }

    async fn select_model<'a>(
        &'a self,
        model: Option<&'a ModelSelection>,
    ) -> Result<(&'a Endpoint, &'a str), String> {
        let selection = model.unwrap_or(&self.default);
        if selection.source == ModelSource::Cloud {
            let cloud = self
                .cloud
                .as_ref()
                .ok_or("Cloud inference is not configured. Choose a local model.")?;
            let available = cloud.models().await.ok_or(
                "Cannot load models from the cloud provider. Check its URL and API key, or configure BARTENDER_CLOUD_MODELS.",
            )?;
            if !available.contains(&selection.id) {
                return Err(
                    "That cloud model is unavailable. Choose a model from the picker.".into(),
                );
            }
            return Ok((&cloud.endpoint, &selection.id));
        }
        let local = self
            .local
            .as_ref()
            .ok_or("Local inference is disabled on this server. Choose a cloud model.")?;
        let id = selection.id.as_str();
        if !valid_local_id(id) {
            return Err("Choose an installed local model from the model menu.".into());
        }
        match local.local_models().await {
            Some(models) if !models.iter().any(|available| available == id) => {
                return Err(format!("Local model {id} is not installed or is cloud-backed. Choose an installed local model or run ollama pull {id} for a local model."));
            }
            None if id != self.default.id => {
                return Err("The local runner’s model list is unavailable. Start the runner and refresh the list.".into());
            }
            _ => {}
        }
        Ok((local, id))
    }
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 200
        && id.bytes().all(|byte| {
            byte.is_ascii_alphanumeric()
                || matches!(byte, b'-' | b'.' | b':' | b'_' | b'/' | b'@' | b'+')
        })
}

fn valid_local_id(id: &str) -> bool {
    valid_id(id) && !id.ends_with("-cloud") && !id.ends_with(":cloud")
}

impl Endpoint {
    fn new(base: &str, key: Option<String>) -> anyhow::Result<Self> {
        let url = Url::parse(base)?;
        let loopback = matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
        anyhow::ensure!(
            url.username().is_empty()
                && url.password().is_none()
                && url.query().is_none()
                && url.fragment().is_none(),
            "Use an inference base URL without credentials, a query, or a fragment"
        );
        if let Some(key) = &key {
            anyhow::ensure!(
                url.scheme() == "https" && !loopback && !key.trim().is_empty(),
                "Cloud inference requires a remote HTTPS base URL and a BARTENDER_CLOUD_API_KEY"
            );
        } else {
            anyhow::ensure!(matches!(url.scheme(), "http" | "https") && loopback,
                "BARTENDER_MODEL_URL must be a loopback OpenAI-compatible URL, e.g. http://127.0.0.1:11434/v1");
        }
        Ok(Self {
            client: Client::builder()
                .timeout(Duration::from_secs(120))
                .redirect(reqwest::redirect::Policy::none())
                .no_proxy()
                .build()?,
            base: Url::parse(&format!("{}/", base.trim_end_matches('/')))?,
            key,
        })
    }

    async fn list<T: serde::de::DeserializeOwned>(&self, path: &str) -> Option<T> {
        let mut request = self.client.get(self.base.join(path).ok()?);
        if let Some(key) = &self.key {
            request = request.bearer_auth(key);
        }
        request
            .timeout(Duration::from_secs(2))
            .send()
            .await
            .ok()?
            .error_for_status()
            .ok()?
            .json()
            .await
            .ok()
    }

    async fn compatible_models(&self) -> Option<Vec<String>> {
        let mut names: Vec<_> = self
            .list::<CompatibleCatalog>("models")
            .await?
            .data
            .into_iter()
            .map(|model| model.id)
            .filter(|id| valid_id(id))
            .collect();
        names.sort();
        names.dedup();
        Some(names)
    }

    async fn local_models(&self) -> Option<Vec<String>> {
        let mut names: Vec<_> = if let Some(tags) = self.list::<OllamaCatalog>("/api/tags").await {
            tags.models
                .into_iter()
                .filter_map(|model| {
                    (model.remote_host.is_none() && model.remote_model.is_none())
                        .then_some(model.name)
                })
                .collect()
        } else {
            self.compatible_models().await?
        };
        names.retain(|id| valid_local_id(id));
        names.sort();
        names.dedup();
        Some(names)
    }

    async fn interpret(&self, text: &str, model: &str) -> Result<Draft, String> {
        let fields = [
            "input_token",
            "input_amount",
            "output_token",
            "minimum_output",
            "split_percent",
            "recipient",
            "unsupported",
            "stake_remainder",
        ];
        let properties = fields
            .iter()
            .map(|field| ((*field).into(), json!({"type": ["string", "null"]})))
            .collect::<serde_json::Map<String, Value>>();
        let schema = json!({"name":"draft_swap","strict":true,
            "schema":{"type":"object","properties":properties,"required":fields,"additionalProperties":false}});
        self.structured_draft(text, model, schema, concat!(
                    "Extract terms for one exact-input DeFi swap with one percentage split and optional staking for the signer. Bartender calls swaps barters and pools kegs. ",
                    "Return JSON fields input_token, input_amount, output_token, minimum_output, split_percent, recipient, unsupported, stake_remainder. ",
                    "Copy token symbols or full token paths, and the literal g1 recipient if present. ",
                    "Use plain decimal strings for amounts and percentage, e.g. \"10\", \"24\", \"20\". ",
                    "minimum_output is the explicit minimum TOTAL output before splitting. Never infer a minimum from a target or quote. ",
                    "Use null for each missing or ambiguous field. 'this wallet' without a literal address means null. ",
                    "The order may span several lines from the same user. Keep earlier details unless the user explicitly updates them. ",
                    "A question asking what the user can do with the remainder is informational. Extract the swap and payment terms and leave stake_remainder null unless explicitly directed to stake. ",
                    "The order can be written in English or Spanish. ",
                    "Set stake_remainder to \"yes\" only when the user explicitly asks to stake the remainder after the transfer for their own wallet through GnoSwap. Otherwise set it to null. Reject other staking recipients, protocols, or amounts as unsupported. ",
                    "For an unsupported action or extra condition set unsupported to a short reason, otherwise null. ",
                    "Do not add, normalize, or guess a token, amount, percentage, or address. ",
                    "Example: 'Swap 10 testnet GNOT for Token X. Send 20% to this wallet and keep the rest. Only proceed if at least 24 Token X.' ",
                    "=> {\"input_token\":\"GNOT\",\"input_amount\":\"10\",\"output_token\":\"Token X\",\"minimum_output\":\"24\",\"split_percent\":\"20\",\"recipient\":null,\"unsupported\":null,\"stake_remainder\":null}"
                )).await
    }

    async fn structured_draft<T: DeserializeOwned>(
        &self,
        text: &str,
        model: &str,
        schema: Value,
        system_prompt: &str,
    ) -> Result<T, String> {
        let cloud = self.key.is_some();
        let location = if cloud { "Cloud" } else { "Local" };
        let endpoint = self
            .base
            .join("chat/completions")
            .map_err(|_| "Invalid inference endpoint.")?;
        let mut transport = self.client.post(endpoint);
        if let Some(key) = &self.key {
            transport = transport.bearer_auth(key);
        }
        let request = json!({
            "model": model,
            "temperature": 0,
            "stream": false,
            "max_tokens": 500,
            "messages": [
                {"role":"system", "content": system_prompt},
                {"role":"user","content":text}
            ],
            "response_format": {"type":"json_schema", "json_schema":schema}
        });
        let response = transport.json(&request).send().await.map_err(|_| {
            if cloud {
                "Cannot reach the cloud provider. Check the configured URL and your connection."
                    .to_owned()
            } else {
                "Cannot reach the local runner. Start it with ollama serve, then retry.".to_owned()
            }
        })?;
        let status = response.status();
        if !status.is_success() {
            return Err(
                if cloud && matches!(status, StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN) {
                    "The cloud provider rejected the credentials. Check BARTENDER_CLOUD_API_KEY and access to the selected model.".into()
                } else if !cloud && status == StatusCode::NOT_FOUND {
                    format!("Local model or endpoint not found. Run ollama pull {model} and check BARTENDER_MODEL_URL ends in /v1.")
                } else {
                    format!("{location} inference returned {status}. Check access and choose a model that accepts JSON schema responses.")
                },
            );
        }
        let value: Value = response.json().await.map_err(|_| {
            format!("The {location} endpoint did not return a valid OpenAI-compatible response.")
        })?;
        let content = value.pointer("/choices/0/message/content").and_then(Value::as_str)
            .ok_or("The selected model returned no draft. Retry, or select a model with structured output support.")?;
        if content.len() > 8192 {
            return Err("The model returned an oversized draft. Try a shorter request.".into());
        }
        serde_json::from_str(content).map_err(|_| {
            "The selected model returned an invalid draft. Rephrase the request or switch to a model with reliable JSON output.".into()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        http::HeaderMap,
        routing::{get, post},
        Json, Router,
    };

    #[tokio::test]
    async fn explicitly_selected_cloud_model_uses_only_the_configured_transport() {
        async fn completion(headers: HeaderMap, Json(body): Json<Value>) -> Json<Value> {
            assert_eq!(headers["authorization"], "Bearer test-key");
            assert_eq!(body["model"], "cloud-test");
            assert_eq!(body["messages"][1]["content"], "Barter 1 GNOT");
            let draft = json!({"input_token": "GNOT", "input_amount": "1"});
            Json(json!({"choices": [{"message": {"content": draft.to_string()}}]}))
        }

        let router = Router::new()
            .route("/v1/chat/completions", post(completion))
            .route(
                "/v1/models",
                get(|headers: HeaderMap| async move {
                    assert_eq!(headers["authorization"], "Bearer test-key");
                    Json(json!({"data": [{"id": "cloud-test"}, {"id": "local-test"}]}))
                }),
            )
            .route(
                "/api/tags",
                get(|| async {
                    Json(json!({"models": [
                        {"name": "local-test"},
                        {"name": "cloud-alias", "remote_model": "hosted"},
                        {"name": "example:cloud"}
                    ]}))
                }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/v1", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        assert!(Endpoint::new(&url, Some("test-key".into())).is_err());
        let local = Endpoint::new(&url, None).unwrap();
        let cloud_selection = ModelSelection {
            id: "cloud-test".into(),
            source: ModelSource::Cloud,
        };
        let mut inference = Inference {
            cloud: None,
            local: Some(local.clone()),
            default: ModelSelection {
                source: ModelSource::Local,
                id: "local-test".into(),
            },
        };
        assert!(inference
            .interpret("Barter 1 GNOT", Some(&cloud_selection))
            .await
            .is_err());
        // Replace the HTTPS transport with the loopback fixture for this test.
        inference.cloud = Some(Cloud {
            endpoint: Endpoint {
                key: Some("test-key".into()),
                ..local
            },
            configured_models: None,
        });
        let catalog = inference.catalog().await;
        assert_eq!(catalog.default.source, ModelSource::Local);
        assert_eq!(catalog.local, ["local-test"]);
        assert_eq!(catalog.cloud, ["cloud-test"]);
        assert!(catalog.contains(&cloud_selection));
        assert!(!serde_json::to_string(&catalog)
            .unwrap()
            .contains("test-key"));
        let unlisted = ModelSelection {
            id: "arbitrary".into(),
            ..cloud_selection.clone()
        };
        assert!(inference
            .interpret("Barter 1 GNOT", Some(&unlisted))
            .await
            .is_err());
        let draft = inference
            .interpret("Barter 1 GNOT", Some(&cloud_selection))
            .await
            .unwrap();
        assert_eq!(draft.input_amount.as_deref(), Some("1"));
        let local_selection = inference.default.clone();
        inference.default = cloud_selection.clone();
        inference.local = None;
        let catalog = inference.catalog().await;
        assert_eq!(catalog.default, cloud_selection);
        assert!(catalog.local.is_empty());
        assert!(inference
            .select_model(Some(&local_selection))
            .await
            .is_err());
        let draft = inference.interpret("Barter 1 GNOT", None).await.unwrap();
        assert_eq!(draft.input_amount.as_deref(), Some("1"));
        server.abort();
    }
}
