use std::sync::Arc;
use std::time::Duration;

use futures_util::Stream;
use serde_json::Value;

use crate::config::Config;
use crate::error::LlmError;
use crate::llm::ndjson::ndjson_stream;
use crate::llm::types::{ChatChunk, ChatRequest, Message, Options, ToolDef};

const RETRY_DELAY: Duration = Duration::from_secs(2);

pub struct LlmClient {
    http: reqwest::Client,
    cfg: Arc<Config>,
}

impl LlmClient {
    pub fn new(cfg: Arc<Config>) -> Result<Self, LlmError> {
        let http = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .https_only(true)
            .connect_timeout(cfg.connect_timeout)
            .build()
            .map_err(|e| LlmError::Transport(e.to_string()))?;
        Ok(Self { http, cfg })
    }

    pub async fn chat_stream(
        &self,
        messages: Vec<Message>,
        tools: Option<Vec<ToolDef>>,
    ) -> Result<impl Stream<Item = Result<ChatChunk, LlmError>> + use<>, LlmError> {
        let body = ChatRequest {
            model: self.cfg.ollama_model.clone(),
            messages,
            think: false,
            stream: true,
            keep_alive: self.cfg.keep_alive.clone(),
            options: Options {
                num_ctx: self.cfg.num_ctx,
                temperature: self.cfg.temperature,
            },
            tools,
        };

        let mut attempt = 0;
        loop {
            match self.send(&body).await {
                Ok(resp) => return Ok(ndjson_stream(resp)),
                Err(e) => {
                    if attempt == 0 && is_retryable(&e) {
                        attempt += 1;
                        tracing::warn!(error = %e, "percobaan ulang sekali setelah jeda");
                        tokio::time::sleep(RETRY_DELAY).await;
                        continue;
                    }
                    return Err(e);
                }
            }
        }
    }

    async fn send(&self, body: &ChatRequest) -> Result<reqwest::Response, LlmError> {
        let url = format!("{}/api/chat", self.cfg.ollama_url);
        let resp = self
            .http
            .post(&url)
            .bearer_auth(&self.cfg.ollama_api_key)
            .json(body)
            .send()
            .await
            .map_err(|e| LlmError::Transport(redact(e.to_string(), &self.cfg.ollama_api_key)))?;

        let status = resp.status();
        if status.is_success() {
            return Ok(resp);
        }

        let text = resp.text().await.unwrap_or_default();
        Err(classify(status.as_u16(), &text))
    }
}

fn classify(status: u16, body: &str) -> LlmError {
    match serde_json::from_str::<Value>(body) {
        Ok(v) => {
            if let Some(d) = v.get("detail").and_then(|d| d.as_str()) {
                LlmError::Gateway { status, detail: d.to_string() }
            } else if let Some(e) = v.get("error").and_then(|e| e.as_str()) {
                LlmError::Ollama { status, detail: e.to_string() }
            } else {
                LlmError::Unrecognized { status }
            }
        }
        Err(_) => LlmError::Unrecognized { status },
    }
}

fn is_retryable(e: &LlmError) -> bool {
    matches!(
        e,
        LlmError::Gateway { status: 502 | 503 | 504, .. } | LlmError::Ollama { status: 503, .. }
    )
}

fn redact(msg: String, secret: &str) -> String {
    if secret.is_empty() {
        return msg;
    }
    msg.replace(secret, "[REDACTED]")
}
