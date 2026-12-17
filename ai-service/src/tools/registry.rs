use std::collections::HashMap;
use std::path::Path;

use serde::Deserialize;
use serde_json::Value;

use crate::llm::types::{ToolDef, ToolFunction};

#[derive(Debug, thiserror::Error)]
pub enum RegistryError {
    #[error("gagal membaca {0}: {1}")]
    Read(String, String),
    #[error("YAML tidak valid di {0}: {1}")]
    Parse(String, String),
    #[error("nama tool ganda: {0}")]
    Duplicate(String),
    #[error("tidak ada satu pun tool terdaftar di {0}")]
    Empty(String),
}

#[derive(Debug, Deserialize)]
struct ConnectorFile {
    connectors: Vec<Connector>,
}

#[derive(Debug, Deserialize)]
struct Connector {
    name: String,
    #[serde(default)]
    base_path: String,
    tools: Vec<RawTool>,
}

#[derive(Debug, Deserialize)]
struct RawTool {
    name: String,
    description: String,
    endpoint: String,
    #[serde(default = "default_method")]
    method: String,
    /// Operasi sensitif: backend wajib meminta konfirmasi pengguna lebih dulu.
    #[serde(default)]
    confirm: bool,
    parameters: Value,
}

fn default_method() -> String {
    "POST".to_string()
}

#[derive(Debug, Clone)]
pub struct ToolSpec {
    pub name: String,
    pub description: String,
    pub connector: String,
    pub path: String,
    pub method: String,
    pub confirm: bool,
    pub parameters: Value,
}

pub struct Registry {
    by_name: HashMap<String, ToolSpec>,
    defs: Vec<ToolDef>,
}

impl Registry {
    pub fn load(path: &str) -> Result<Self, RegistryError> {
        let p = Path::new(path);
        let mut files: Vec<std::path::PathBuf> = Vec::new();

        if p.is_dir() {
            let entries = std::fs::read_dir(p)
                .map_err(|e| RegistryError::Read(path.to_string(), e.to_string()))?;
            for entry in entries.flatten() {
                let ep = entry.path();
                let ext = ep.extension().and_then(|e| e.to_str()).unwrap_or("");
                if ext == "yaml" || ext == "yml" {
                    files.push(ep);
                }
            }
            files.sort();
        } else {
            files.push(p.to_path_buf());
        }

        let mut by_name: HashMap<String, ToolSpec> = HashMap::new();
        let mut defs = Vec::new();

        for file in files {
            let label = file.display().to_string();
            let text = std::fs::read_to_string(&file)
                .map_err(|e| RegistryError::Read(label.clone(), e.to_string()))?;
            let parsed: ConnectorFile = serde_yaml_ng::from_str(&text)
                .map_err(|e| RegistryError::Parse(label.clone(), e.to_string()))?;

            for connector in parsed.connectors {
                for raw in connector.tools {
                    if by_name.contains_key(&raw.name) {
                        return Err(RegistryError::Duplicate(raw.name));
                    }
                    let spec = ToolSpec {
                        name: raw.name.clone(),
                        description: raw.description.clone(),
                        connector: connector.name.clone(),
                        path: format!(
                            "{}{}",
                            connector.base_path.trim_end_matches('/'),
                            raw.endpoint
                        ),
                        method: raw.method.to_uppercase(),
                        confirm: raw.confirm,
                        parameters: raw.parameters.clone(),
                    };
                    defs.push(ToolDef {
                        kind: "function".to_string(),
                        function: ToolFunction {
                            name: raw.name.clone(),
                            description: raw.description,
                            parameters: raw.parameters,
                        },
                    });
                    by_name.insert(raw.name, spec);
                }
            }
        }

        if by_name.is_empty() {
            return Err(RegistryError::Empty(path.to_string()));
        }
        Ok(Self { by_name, defs })
    }

    pub fn get(&self, name: &str) -> Option<&ToolSpec> {
        self.by_name.get(name)
    }

    /// Definisi yang dikirim ke LLM, disaring oleh hak akses pengguna.
    pub fn defs_for(&self, allowed: &[String]) -> Vec<ToolDef> {
        if allowed.is_empty() {
            return Vec::new();
        }
        self.defs
            .iter()
            .filter(|d| allowed.iter().any(|a| a == &d.function.name))
            .cloned()
            .collect()
    }

    pub fn names(&self) -> Vec<&str> {
        self.by_name.keys().map(|s| s.as_str()).collect()
    }

    pub fn len(&self) -> usize {
        self.by_name.len()
    }
}
