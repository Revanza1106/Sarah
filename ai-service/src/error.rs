use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};

#[derive(Debug, thiserror::Error)]
pub enum LlmError {
    #[error("gagal menghubungi LLM: {0}")]
    Transport(String),
    #[error("gateway menolak ({status}): {detail}")]
    Gateway { status: u16, detail: String },
    #[error("ollama error ({status}): {detail}")]
    Ollama { status: u16, detail: String },
    #[error("respons tidak dikenali ({status})")]
    Unrecognized { status: u16 },
    #[error("baris NDJSON tidak bisa diurai: {0}")]
    Decode(String),
    #[error("stream terputus sebelum selesai")]
    StreamIncomplete,
}

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("token tidak valid atau kedaluwarsa")]
    Unauthorized,
    #[error("tool tidak terdaftar: {0}")]
    UnknownTool(String),
    #[error("argumen tool tidak valid: {0}")]
    InvalidArguments(String),
    #[error("pengguna tidak berhak menjalankan tool {0}")]
    ToolForbidden(String),
    #[error("stream aktif melebihi batas")]
    TooManyStreams,
    #[error("antrean penuh")]
    QueueFull,
    #[error("batas waktu pesan terlampaui")]
    Timeout,
    #[error("LLM tidak tersedia")]
    LlmUnavailable,
    #[error("kesalahan integrasi: {0}")]
    Integration(String),
    #[error("kesalahan internal: {0}")]
    Internal(String),
    #[error("suara tidak dikenali")]
    SpeakerUnknown,
}

impl AppError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Unauthorized => "unauthorized",
            Self::UnknownTool(_) => "unknown_tool",
            Self::InvalidArguments(_) => "invalid_arguments",
            Self::ToolForbidden(_) => "tool_forbidden",
            Self::TooManyStreams => "too_many_streams",
            Self::QueueFull => "queue_full",
            Self::Timeout => "timeout",
            Self::LlmUnavailable => "llm_unavailable",
            Self::Integration(_) => "integration_error",
            Self::Internal(_) => "internal_error",
            Self::SpeakerUnknown => "speaker_unknown",
        }
    }

    pub fn status(&self) -> StatusCode {
        match self {
            Self::Unauthorized => StatusCode::UNAUTHORIZED,
            Self::ToolForbidden(_) | Self::SpeakerUnknown => StatusCode::FORBIDDEN,
            Self::UnknownTool(_) | Self::InvalidArguments(_) => StatusCode::BAD_REQUEST,
            Self::TooManyStreams | Self::QueueFull => StatusCode::TOO_MANY_REQUESTS,
            Self::Timeout => StatusCode::GATEWAY_TIMEOUT,
            Self::LlmUnavailable => StatusCode::SERVICE_UNAVAILABLE,
            Self::Integration(_) | Self::Internal(_) => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }

    pub fn user_message(&self) -> &'static str {
        match self {
            Self::Unauthorized => "Sesi Anda sudah berakhir. Muat ulang halaman.",
            Self::UnknownTool(_) | Self::InvalidArguments(_) => {
                "Permintaan tidak bisa diproses. Coba ulangi dengan kalimat lain."
            }
            Self::ToolForbidden(_) => "Anda tidak punya akses untuk tindakan ini.",
            Self::TooManyStreams => "Anda sedang punya percakapan lain yang berjalan.",
            Self::QueueFull => "Layanan sedang sibuk. Coba lagi sebentar.",
            Self::Timeout => "Permintaan terlalu lama. Coba ulangi.",
            Self::LlmUnavailable => "Layanan AI sedang tidak tersedia. Coba lagi sebentar.",
            Self::Integration(_) | Self::Internal(_) => "Terjadi kesalahan. Tim kami sudah dicatat.",
            Self::SpeakerUnknown => {
                "Maaf, saya belum mengenal suara ini. Silakan daftar dulu, atau ketik pesan Anda."
            }
        }
    }
}

impl From<LlmError> for AppError {
    fn from(e: LlmError) -> Self {
        match e {
            LlmError::Transport(d) => {
                tracing::warn!(detail = %d, "transport ke LLM gagal");
                AppError::LlmUnavailable
            }
            LlmError::Gateway { status, detail } => match status {
                401 => {
                    tracing::error!(detail = %detail, "API key ditolak gateway, perlu alert tim AI");
                    AppError::LlmUnavailable
                }
                403 => {
                    tracing::error!(detail = %detail, "gateway menolak, kemungkinan bug integrasi atau model di luar allowlist");
                    AppError::Integration(detail)
                }
                404 => {
                    tracing::error!(detail = %detail, "endpoint tidak ditemukan, periksa prefix /llm");
                    AppError::Integration(detail)
                }
                502 | 503 => {
                    tracing::error!(detail = %detail, "gateway tidak sehat");
                    AppError::LlmUnavailable
                }
                504 => AppError::Timeout,
                _ => {
                    tracing::error!(status, detail = %detail, "status gateway tak terduga");
                    AppError::LlmUnavailable
                }
            },
            LlmError::Ollama { status, detail } => match status {
                400 => {
                    tracing::error!(detail = %detail, "request ke Ollama tidak valid");
                    AppError::Integration(detail)
                }
                404 => {
                    tracing::error!(detail = %detail, "model tidak ditemukan, periksa OLLAMA_MODEL");
                    AppError::Integration(detail)
                }
                _ => {
                    tracing::error!(status, detail = %detail, "Ollama gagal");
                    AppError::LlmUnavailable
                }
            },
            LlmError::Unrecognized { status } => {
                tracing::error!(status, "respons bukan JSON, periksa URL dan prefix /llm");
                AppError::Integration(format!("respons tidak dikenali, status {status}"))
            }
            LlmError::Decode(d) => {
                tracing::error!(detail = %d, "gagal mengurai NDJSON");
                AppError::Internal("decode".into())
            }
            LlmError::StreamIncomplete => {
                tracing::warn!("stream terputus tanpa done:true");
                AppError::LlmUnavailable
            }
        }
    }
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let body = serde_json::json!({
            "error": { "code": self.code(), "message": self.user_message() }
        });
        tracing::warn!(code = self.code(), detail = %self, "request gagal");
        (self.status(), axum::Json(body)).into_response()
    }
}
