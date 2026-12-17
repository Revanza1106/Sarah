use axum::http::HeaderMap;
use jsonwebtoken::{Algorithm, DecodingKey, Validation, decode};
use serde::{Deserialize, Serialize};

use crate::error::AppError;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Claims {
    pub sub: String,
    pub exp: usize,
    #[serde(default)]
    pub tools: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct UserContext {
    pub user_id: String,
    pub allowed_tools: Vec<String>,
}

pub fn verify(headers: &HeaderMap, secret: &str) -> Result<UserContext, AppError> {
    let raw = headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .ok_or(AppError::Unauthorized)?;

    let mut validation = Validation::new(Algorithm::HS256);
    validation.validate_exp = true;

    let key = DecodingKey::from_secret(secret.as_bytes())
        .map_err(|e| AppError::Internal(format!("JWT_SECRET tidak bisa dipakai: {e}")))?;

    let data = decode::<Claims>(raw.trim(), &key, &validation)
    .map_err(|e| {
        tracing::debug!(error = %e, "token chat ditolak");
        AppError::Unauthorized
    })?;

    if data.claims.sub.trim().is_empty() {
        return Err(AppError::Unauthorized);
    }

    Ok(UserContext {
        user_id: data.claims.sub,
        allowed_tools: data.claims.tools,
    })
}
