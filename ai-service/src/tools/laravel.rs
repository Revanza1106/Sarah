use std::sync::Arc;

use serde_json::Value;

use crate::config::Config;
use crate::error::AppError;
use crate::http::auth::UserContext;
use crate::tools::registry::ToolSpec;

pub struct ToolExecutor {
    http: reqwest::Client,
    cfg: Arc<Config>,
}

impl ToolExecutor {
    pub fn new(cfg: Arc<Config>) -> Result<Self, AppError> {
        let http = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(cfg.connect_timeout)
            .timeout(cfg.tool_timeout)
            .build()
            .map_err(|e| AppError::Internal(e.to_string()))?;
        Ok(Self { http, cfg })
    }

    pub async fn execute(
        &self,
        spec: &ToolSpec,
        args: &Value,
        user: &UserContext,
    ) -> Result<String, AppError> {
        let url = format!("{}{}", self.cfg.laravel_internal_url, spec.path);

        let req = match spec.method.as_str() {
            "GET" => self.http.get(&url).query(args),
            _ => self.http.post(&url).json(args),
        };

        let resp = req
            .header("X-Service-Token", &self.cfg.laravel_service_token)
            .header("X-CMS-User-Id", &user.user_id)
            .header("X-Request-Id", uuid::Uuid::new_v4().to_string())
            .send()
            .await
            .map_err(|e| {
                tracing::error!(tool = %spec.name, error = %e, "gagal memanggil Laravel");
                AppError::Integration("tool tidak bisa dijalankan".into())
            })?;

        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();

        if status == reqwest::StatusCode::FORBIDDEN || status == reqwest::StatusCode::UNAUTHORIZED {
            return Err(AppError::ToolForbidden(spec.name.clone()));
        }
        if !status.is_success() {
            tracing::error!(tool = %spec.name, status = status.as_u16(), "Laravel menolak tool");
            return Err(AppError::Integration(format!(
                "tool {} gagal dengan status {}",
                spec.name,
                status.as_u16()
            )));
        }

        Ok(truncate(body, self.cfg.max_tool_result_bytes))
    }
}

fn truncate(mut s: String, max_bytes: usize) -> String {
    if s.len() <= max_bytes {
        return s;
    }
    let mut cut = max_bytes;
    while cut > 0 && !s.is_char_boundary(cut) {
        cut -= 1;
    }
    s.truncate(cut);
    s.push_str("...(dipotong)");
    s
}

#[cfg(test)]
mod tests {
    use super::truncate;

    #[test]
    fn memotong_pada_batas_karakter_utf8() {
        let s = "aku menyukai kopi pagi".repeat(10);
        let out = truncate(s, 25);
        assert!(out.ends_with("...(dipotong)"));
        assert!(out.len() < 60);
    }

    #[test]
    fn membiarkan_hasil_pendek() {
        assert_eq!(truncate("[]".to_string(), 100), "[]");
    }
}
