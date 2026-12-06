use crate::intent::InterpretRequest;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelSource {
    Local,
    Cloud,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct ModelSelection {
    pub source: ModelSource,
    pub id: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct ModelCatalog {
    pub default: ModelSelection,
    pub local: Vec<String>,
    pub cloud: Vec<String>,
}

impl ModelCatalog {
    pub fn contains(&self, selection: &ModelSelection) -> bool {
        match selection.source {
            ModelSource::Local => self.local.contains(&selection.id),
            ModelSource::Cloud => self.cloud.contains(&selection.id),
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct InferenceRequest {
    #[serde(flatten)]
    pub order: InterpretRequest,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<ModelSelection>,
}
