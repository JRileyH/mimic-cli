//! The server's answers, as the OpenAPI spec (`/api/openapi.json`) describes them. Only the parts
//! the command line reads are here; `--json` prints what the server sent, all of it.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Problem {
    pub text: String,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub field: Option<String>,
}

/// `GET /api`: what this server can do.
#[derive(Debug, Clone, Deserialize)]
pub struct Meta {
    pub version: String,
    #[serde(default)]
    pub fingerprint: String,
    #[serde(default)]
    pub types: Vec<TypeInfo>,
    #[serde(default)]
    pub outputs: Vec<OutputInfo>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct TypeInfo {
    pub name: String,
    #[serde(default)]
    pub flows: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct OutputInfo {
    pub name: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub media_type: String,
    #[serde(default)]
    pub renders: Vec<String>,
    #[serde(default)]
    pub options: BTreeMap<String, OptionInfo>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct OptionInfo {
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub default: Value,
    #[serde(default)]
    pub description: String,
}

impl Meta {
    /// Every flow the server has, in the order it lists them.
    pub fn flows(&self) -> Vec<&str> {
        let mut flows: Vec<&str> = Vec::new();
        for flow in self.types.iter().flat_map(|info| info.flows.iter()) {
            if !flows.contains(&flow.as_str()) {
                flows.push(flow);
            }
        }
        flows
    }

    pub fn flows_for(&self, type_name: &str) -> Vec<&str> {
        self.types
            .iter()
            .filter(|info| info.name == type_name)
            .flat_map(|info| info.flows.iter().map(String::as_str))
            .collect()
    }
}

/// `GET /api/records`.
#[derive(Debug, Clone, Deserialize)]
pub struct RecordList {
    pub records: Vec<RecordSummary>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordSummary {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub slug: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub etag: String,
}

/// `PUT /api/records/{id}`.
#[derive(Debug, Clone, Deserialize)]
pub struct RecordSaved {
    pub id: String,
    pub etag: String,
    #[serde(default)]
    pub notes: Vec<String>,
}

/// `POST /api/check`.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct CheckResult {
    pub ok: bool,
    #[serde(default)]
    pub problems: Vec<Problem>,
    #[serde(default)]
    pub records_read: u64,
}

/// `POST /api/renders`.
#[derive(Debug, Clone, Deserialize)]
pub struct RenderResult {
    pub artifacts: Vec<Artifact>,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Artifact {
    pub name: String,
    #[serde(default)]
    pub media_type: String,
    pub url: String,
    #[serde(default)]
    pub bytes: u64,
}

/// `POST`/`PUT /api/previews`.
#[derive(Debug, Clone, Deserialize)]
pub struct Preview {
    pub id: String,
    pub url: String,
    #[serde(default)]
    pub open_pages: u64,
}
