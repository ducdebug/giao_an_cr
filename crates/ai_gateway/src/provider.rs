use std::time::Duration;

use async_trait::async_trait;
use reqwest::Client;
use serde_json::{Value, json};
use thiserror::Error;
use tokio_util::sync::CancellationToken;

const KEYRING_SERVICE: &str = "GhepGiaoAn";
const KEYRING_USER: &str = "ai_api_key";

#[derive(Debug, Error)]
pub enum ProviderError {
    #[error("Chưa cấu hình khóa API cho AI")]
    MissingApiKey,

    #[error("Mất kết nối mạng tới dịch vụ AI: {0}")]
    Network(String),

    #[error("AI phản hồi quá thời gian chờ")]
    Timeout,

    #[error("Đã hủy yêu cầu theo yêu cầu người dùng")]
    Cancelled,

    #[error("Lỗi xác thực hoặc hạn mức tài khoản AI (HTTP {status})")]
    AuthOrQuota { status: u16 },

    #[error("Lỗi tạm thời từ máy chủ AI (HTTP {status}): {body}")]
    TransientHttp { status: u16, body: String },

    #[error("Phản hồi dịch vụ AI không hợp lệ: {0}")]
    InvalidResponse(String),
}

impl ProviderError {
    pub fn is_retryable(&self) -> bool {
        matches!(
            self,
            Self::Network(_) | Self::Timeout | Self::TransientHttp { .. }
        )
    }
}

/// Trừu tượng hóa nhà cung cấp AI (AI-P-06).
#[async_trait]
pub trait AiProvider: Send + Sync {
    async fn fix_region(
        &self,
        system_prompt: &str,
        user_payload: &str,
        response_schema: &Value,
        timeout: Duration,
        cancel: CancellationToken,
    ) -> Result<String, ProviderError>;

    async fn health_check(&self, timeout: Duration) -> Result<(), ProviderError>;
}

/// Lưu trữ khóa API an toàn trong Windows Credential Manager (FR-ST-04, NFR-S-01).
pub struct KeyringSecretStore;

impl KeyringSecretStore {
    pub fn save_api_key(api_key: &str) -> Result<(), String> {
        let entry = keyring::Entry::new(KEYRING_SERVICE, KEYRING_USER)
            .map_err(|e| format!("Không truy cập được Credential Manager: {e}"))?;
        if api_key.trim().is_empty() {
            let _ = entry.delete_credential();
            return Ok(());
        }
        entry
            .set_password(api_key.trim())
            .map_err(|e| format!("Không lưu được khóa API: {e}"))
    }

    pub fn load_api_key() -> Option<String> {
        let entry = keyring::Entry::new(KEYRING_SERVICE, KEYRING_USER).ok()?;
        entry.get_password().ok().filter(|s| !s.trim().is_empty())
    }

    pub fn has_api_key() -> bool {
        Self::load_api_key().is_some()
    }
}

/// Adapter cho Google Gemini API (`generateContent` với JSON structured output).
pub struct GeminiProvider {
    client: Client,
    api_key: String,
    model: String,
    endpoint_base: String,
}

impl GeminiProvider {
    pub fn new(api_key: String, model: String, custom_endpoint: String) -> Self {
        let endpoint_base = if custom_endpoint.trim().is_empty() {
            "https://generativelanguage.googleapis.com/v1beta".to_string()
        } else {
            custom_endpoint.trim_end_matches('/').to_string()
        };
        let model = if model.trim().is_empty() {
            "gemini-2.5-flash".to_string()
        } else {
            model
        };
        Self {
            client: Client::new(),
            api_key,
            model,
            endpoint_base,
        }
    }
}

#[async_trait]
impl AiProvider for GeminiProvider {
    async fn fix_region(
        &self,
        system_prompt: &str,
        user_payload: &str,
        _response_schema: &Value,
        timeout: Duration,
        cancel: CancellationToken,
    ) -> Result<String, ProviderError> {
        if self.api_key.trim().is_empty() {
            return Err(ProviderError::MissingApiKey);
        }
        let url = format!(
            "{}/models/{}:generateContent",
            self.endpoint_base, self.model
        );
        let body = json!({
            "systemInstruction": {
                "parts": [{ "text": system_prompt }]
            },
            "contents": [{
                "role": "user",
                "parts": [{ "text": user_payload }]
            }],
            "generationConfig": {
                "temperature": 0.1,
                "responseMimeType": "application/json"
            }
        });

        let req_fut = self
            .client
            .post(&url)
            .header("x-goog-api-key", &self.api_key)
            .json(&body)
            .send();

        let resp = await_with_timeout_and_cancel(req_fut, timeout, cancel).await?;
        let status = resp.status().as_u16();
        let text = resp
            .text()
            .await
            .map_err(|e| ProviderError::Network(e.to_string()))?;
        map_http_status(status, &text)?;

        let v: Value = serde_json::from_str(&text)
            .map_err(|e| ProviderError::InvalidResponse(e.to_string()))?;
        let content = v["candidates"][0]["content"]["parts"][0]["text"]
            .as_str()
            .ok_or_else(|| {
                ProviderError::InvalidResponse("Thiếu candidates[0].content.parts[0].text".into())
            })?;
        Ok(content.to_string())
    }

    async fn health_check(&self, timeout: Duration) -> Result<(), ProviderError> {
        if self.api_key.trim().is_empty() {
            return Err(ProviderError::MissingApiKey);
        }
        let url = format!("{}/models/{}", self.endpoint_base, self.model);
        let req_fut = self
            .client
            .get(&url)
            .header("x-goog-api-key", &self.api_key)
            .send();
        let resp =
            await_with_timeout_and_cancel(req_fut, timeout, CancellationToken::new()).await?;
        let status = resp.status().as_u16();
        let text = resp.text().await.unwrap_or_default();
        map_http_status(status, &text)
    }
}

/// Adapter cho OpenAI-compatible API (`/v1/chat/completions`, hỗ trợ OpenAI, OpenRouter, Ollama...).
pub struct OpenAiCompatibleProvider {
    client: Client,
    api_key: String,
    model: String,
    endpoint_url: String,
}

impl OpenAiCompatibleProvider {
    pub fn new(api_key: String, model: String, custom_endpoint: String) -> Self {
        let endpoint_url = if custom_endpoint.trim().is_empty() {
            "https://api.openai.com/v1/chat/completions".to_string()
        } else {
            let trimmed = custom_endpoint.trim_end_matches('/');
            if trimmed.ends_with("/chat/completions") {
                trimmed.to_string()
            } else {
                format!("{trimmed}/chat/completions")
            }
        };
        let model = if model.trim().is_empty() {
            "gpt-4o-mini".to_string()
        } else {
            model
        };
        Self {
            client: Client::new(),
            api_key,
            model,
            endpoint_url,
        }
    }
}

#[async_trait]
impl AiProvider for OpenAiCompatibleProvider {
    async fn fix_region(
        &self,
        system_prompt: &str,
        user_payload: &str,
        _response_schema: &Value,
        timeout: Duration,
        cancel: CancellationToken,
    ) -> Result<String, ProviderError> {
        if self.api_key.trim().is_empty() {
            return Err(ProviderError::MissingApiKey);
        }
        let body = json!({
            "model": self.model,
            "temperature": 0.1,
            "response_format": { "type": "json_object" },
            "messages": [
                { "role": "system", "content": system_prompt },
                { "role": "user", "content": user_payload }
            ]
        });

        let req_fut = self
            .client
            .post(&self.endpoint_url)
            .bearer_auth(&self.api_key)
            .json(&body)
            .send();

        let resp = await_with_timeout_and_cancel(req_fut, timeout, cancel).await?;
        let status = resp.status().as_u16();
        let text = resp
            .text()
            .await
            .map_err(|e| ProviderError::Network(e.to_string()))?;
        map_http_status(status, &text)?;

        let v: Value = serde_json::from_str(&text)
            .map_err(|e| ProviderError::InvalidResponse(e.to_string()))?;
        let content = v["choices"][0]["message"]["content"]
            .as_str()
            .ok_or_else(|| {
                ProviderError::InvalidResponse("Thiếu choices[0].message.content".into())
            })?;
        Ok(content.to_string())
    }

    async fn health_check(&self, timeout: Duration) -> Result<(), ProviderError> {
        if self.api_key.trim().is_empty() {
            return Err(ProviderError::MissingApiKey);
        }
        let models_url = self
            .endpoint_url
            .trim_end_matches("/chat/completions")
            .to_string()
            + "/models";
        let req_fut = self
            .client
            .get(&models_url)
            .bearer_auth(&self.api_key)
            .send();
        let resp =
            await_with_timeout_and_cancel(req_fut, timeout, CancellationToken::new()).await?;
        let status = resp.status().as_u16();
        let text = resp.text().await.unwrap_or_default();
        map_http_status(status, &text)
    }
}

/// Tạo provider tương ứng từ cấu hình (`"gemini"` hoặc `"openai"`).
pub fn build_provider(
    provider_kind: &str,
    api_key: String,
    model: String,
    endpoint: String,
) -> Box<dyn AiProvider> {
    if provider_kind.eq_ignore_ascii_case("openai") {
        Box::new(OpenAiCompatibleProvider::new(api_key, model, endpoint))
    } else {
        Box::new(GeminiProvider::new(api_key, model, endpoint))
    }
}

async fn await_with_timeout_and_cancel<F>(
    fut: F,
    timeout: Duration,
    cancel: CancellationToken,
) -> Result<reqwest::Response, ProviderError>
where
    F: std::future::Future<Output = Result<reqwest::Response, reqwest::Error>>,
{
    tokio::select! {
        _ = cancel.cancelled() => Err(ProviderError::Cancelled),
        _ = tokio::time::sleep(timeout) => Err(ProviderError::Timeout),
        res = fut => res.map_err(|e| {
            if e.is_timeout() {
                ProviderError::Timeout
            } else {
                ProviderError::Network(e.to_string())
            }
        }),
    }
}

fn map_http_status(status: u16, body: &str) -> Result<(), ProviderError> {
    if (200..300).contains(&status) {
        return Ok(());
    }
    if matches!(status, 401..=403) {
        return Err(ProviderError::AuthOrQuota { status });
    }
    if status == 429 || status >= 500 {
        return Err(ProviderError::TransientHttp {
            status,
            body: body.chars().take(200).collect(),
        });
    }
    Err(ProviderError::InvalidResponse(format!(
        "HTTP {status}: {}",
        body.chars().take(200).collect::<String>()
    )))
}
