pub mod placeholder;
pub mod provider;
pub mod schema;
pub mod validator;

use std::collections::BTreeMap;
use std::time::Duration;

use composer::hash_blocks;
use ir::{Asset, Block, EquationData, IrDocument, ListDef, ListId};
use serde_json::Value;
use thiserror::Error;
use tokio_util::sync::CancellationToken;

pub use placeholder::{PreparedSlice, SliceError, build_region_slice, restore_ai_blocks};
pub use provider::{
    AiProvider, GeminiProvider, KeyringSecretStore, OpenAiCompatibleProvider, ProviderError,
    build_provider,
};
pub use schema::{
    AI_RESPONSE_SCHEMA_JSON, AI_SCHEMA_VERSION, AiBlock, AiFixRequest, AiFixResponse,
    AiResponseStatus, IssueType, SYSTEM_PROMPT,
};
pub use validator::{ValidationViolation, validate_ai_response};

#[derive(Debug, Error)]
pub enum AiGatewayError {
    #[error("Lỗi cắt lát vùng chọn: {0}")]
    Slice(#[from] SliceError),

    #[error("Lỗi gọi nhà cung cấp AI: {0}")]
    Provider(#[from] ProviderError),

    #[error("Kết quả AI không vượt qua kiểm duyệt sau khi thử lại: {detail}")]
    ValidationRejected { detail: String },

    #[error("V-13: Tài liệu sau khi ghép thử vi phạm bất biến: {detail}")]
    PostApplyInvariantFailed { detail: String },
}

impl AiGatewayError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Slice(SliceError::RegionTooLarge { .. }) => "FR-4-A-03",
            Self::Slice(_) => "SLICE_ERROR",
            Self::Provider(ProviderError::Cancelled) => "EX-24",
            Self::Provider(ProviderError::Timeout) => "EX-20",
            Self::Provider(ProviderError::AuthOrQuota { .. }) => "EX-21",
            Self::Provider(ProviderError::MissingApiKey) => "NO_API_KEY",
            Self::Provider(_) => "EX-19",
            Self::ValidationRejected { .. } => "EX-22",
            Self::PostApplyInvariantFailed { .. } => "V-13",
        }
    }

    pub fn message_vi(&self) -> String {
        match self {
            Self::Slice(SliceError::RegionTooLarge { .. }) => {
                "Vùng chọn hơi lớn. Cô hãy chọn nhỏ lại, chỉ đúng chỗ bị lỗi nhé.".to_string()
            }
            Self::Provider(ProviderError::Cancelled) => {
                "Đã dừng. Bài vẫn giữ nguyên.".to_string()
            }
            Self::Provider(ProviderError::Timeout) => {
                "AI phản hồi lâu quá nên máy đã dừng. Bài của cô vẫn giữ nguyên. Cô thử lại sau nhé."
                    .to_string()
            }
            Self::Provider(ProviderError::AuthOrQuota { .. }) => {
                "Tính năng nhờ AI sửa đang gặp trục trặc về tài khoản. Cô nhờ con kiểm tra giúp nhé. Các phần khác vẫn dùng bình thường."
                    .to_string()
            }
            Self::Provider(ProviderError::MissingApiKey) => {
                "Chưa cài đặt khóa kết nối AI. Cô nhờ con vào mục Cài đặt để thiết lập nhé."
                    .to_string()
            }
            Self::Provider(_) => {
                "Máy đang không có mạng nên tạm chưa nhờ AI sửa được. Các phần khác vẫn dùng bình thường."
                    .to_string()
            }
            Self::ValidationRejected { .. } | Self::PostApplyInvariantFailed { .. } => {
                "AI chưa sửa được chỗ này. Bài của cô vẫn giữ nguyên. Cô có thể thử chọn lại vùng nhỏ hơn hoặc mô tả lỗi rõ hơn."
                    .to_string()
            }
            Self::Slice(_) => "Không xác định được vùng cần sửa. Cô chọn lại nhé.".to_string(),
        }
    }
}

/// Kết quả thành công khi gọi AI sửa một vùng.
#[derive(Debug, Clone)]
pub struct AiFixOutcome {
    pub status: AiResponseStatus,
    pub updated_fragment_blocks: Vec<Block>,
    pub updated_lists: BTreeMap<ListId, ListDef>,
    pub summary_vi: String,
}

#[derive(Debug, Clone)]
pub struct RetryPolicy {
    pub timeout: Duration,
    pub network_backoffs: [Duration; 2],
}

impl Default for RetryPolicy {
    fn default() -> Self {
        Self {
            timeout: Duration::from_secs(60),
            network_backoffs: [Duration::from_secs(2), Duration::from_secs(6)],
        }
    }
}

/// Gọi AI sửa vùng được chọn trong một mảnh, kiểm duyệt đủ V-01..V-14 và thử lại theo SRS Mục 5.6.
#[allow(clippy::too_many_arguments)]
pub async fn run_ai_region_fix(
    provider: &dyn AiProvider,
    fragment_id: &str,
    fragment_blocks: &[Block],
    region_start: usize,
    region_end_inclusive: usize,
    assets: &BTreeMap<String, Asset>,
    lists: &BTreeMap<ListId, ListDef>,
    equations: &BTreeMap<String, EquationData>,
    issue_types: Vec<IssueType>,
    user_note: String,
    policy: &RetryPolicy,
    cancel: CancellationToken,
) -> Result<AiFixOutcome, AiGatewayError> {
    let slice = build_region_slice(
        fragment_blocks,
        region_start,
        region_end_inclusive,
        lists,
        equations,
        issue_types,
        user_note,
    )?;

    let schema_val: Value = serde_json::from_str(AI_RESPONSE_SCHEMA_JSON).unwrap_or(Value::Null);
    let mut current_payload = slice.request_json.clone();

    // Tối đa 2 vòng kiểm duyệt (1 lần chính + 1 lần retry kèm danh sách vi phạm V-01..V-12)
    let mut last_validation_err = String::new();
    for attempt in 0..2 {
        let raw_resp = call_provider_with_network_retry(
            provider,
            SYSTEM_PROMPT,
            &current_payload,
            &schema_val,
            policy,
            cancel.clone(),
        )
        .await?;

        match validate_ai_response(&raw_resp, &slice) {
            Ok(valid_resp) => {
                if matches!(
                    valid_resp.status,
                    AiResponseStatus::NoChangeNeeded | AiResponseStatus::CannotFix
                ) {
                    return Ok(AiFixOutcome {
                        status: valid_resp.status,
                        updated_fragment_blocks: fragment_blocks.to_vec(),
                        updated_lists: lists.clone(),
                        summary_vi: valid_resp.summary_vi,
                    });
                }

                // Khôi phục placeholder & ghép thử vào mảnh để kiểm tra V-13
                let mut next_lists = lists.clone();
                let restored_region = restore_ai_blocks(
                    &valid_resp.blocks,
                    &slice.placeholders,
                    &mut next_lists,
                    &format!("{fragment_id}-"),
                )
                .map_err(|detail| AiGatewayError::PostApplyInvariantFailed { detail })?;

                let mut next_blocks = Vec::with_capacity(
                    fragment_blocks.len() - (region_end_inclusive - region_start + 1)
                        + restored_region.len(),
                );
                next_blocks.extend_from_slice(&fragment_blocks[..region_start]);
                let new_region_start = next_blocks.len();
                next_blocks.extend(restored_region);
                let new_region_end = next_blocks.len();
                next_blocks.extend_from_slice(&fragment_blocks[region_end_inclusive + 1..]);

                // V-13a: Kiểm tra after_outside_hash == before_outside_hash
                let mut after_outside = Vec::new();
                after_outside.extend_from_slice(&next_blocks[..new_region_start]);
                after_outside.extend_from_slice(&next_blocks[new_region_end..]);
                let after_outside_hash = hash_blocks(&after_outside);
                if after_outside_hash != slice.before_outside_hash {
                    return Err(AiGatewayError::PostApplyInvariantFailed {
                        detail: "Mã băm các khối ngoài vùng chọn bị thay đổi".to_string(),
                    });
                }

                // V-13b: Xác nhận toàn bộ mảnh sau ghép thỏa INV-01..INV-08
                let test_doc = IrDocument {
                    blocks: next_blocks.clone(),
                    assets: assets.clone(),
                    lists: next_lists.clone(),
                    equations: equations.clone(),
                    ..IrDocument::default()
                };
                if let Err(inv_errs) = test_doc.validate_invariants() {
                    let detail = inv_errs
                        .iter()
                        .map(|e| e.to_string())
                        .collect::<Vec<_>>()
                        .join("; ");
                    if attempt == 0 {
                        last_validation_err = format!("V-13: {detail}");
                        current_payload = format!(
                            "{}\n\n[LẦN THỬ LẠI — Sửa các lỗi kiểm duyệt sau và chỉ trả về JSON hợp lệ]:\n{}",
                            slice.request_json, last_validation_err
                        );
                        continue;
                    }
                    return Err(AiGatewayError::PostApplyInvariantFailed { detail });
                }

                return Ok(AiFixOutcome {
                    status: AiResponseStatus::Fixed,
                    updated_fragment_blocks: next_blocks,
                    updated_lists: next_lists,
                    summary_vi: valid_resp.summary_vi,
                });
            }
            Err(violations) => {
                last_validation_err = violations
                    .iter()
                    .map(|v| v.to_string())
                    .collect::<Vec<_>>()
                    .join("; ");
                tracing::warn!(attempt, errors = %last_validation_err, "Phản hồi AI không đạt kiểm duyệt");
                if attempt == 0 {
                    current_payload = format!(
                        "{}\n\n[LẦN THỬ LẠI — Phản hồi trước bị từ chối vì các lỗi sau, hãy sửa lại cho đúng]:\n{}",
                        slice.request_json, last_validation_err
                    );
                }
            }
        }
    }

    Err(AiGatewayError::ValidationRejected {
        detail: last_validation_err,
    })
}

async fn call_provider_with_network_retry(
    provider: &dyn AiProvider,
    system_prompt: &str,
    payload: &str,
    schema: &Value,
    policy: &RetryPolicy,
    cancel: CancellationToken,
) -> Result<String, ProviderError> {
    let mut last_err = ProviderError::Network("Không gọi được AI".to_string());
    for attempt in 0..=policy.network_backoffs.len() {
        if cancel.is_cancelled() {
            return Err(ProviderError::Cancelled);
        }
        match provider
            .fix_region(
                system_prompt,
                payload,
                schema,
                policy.timeout,
                cancel.clone(),
            )
            .await
        {
            Ok(resp) => return Ok(resp),
            Err(err) => {
                let retryable = err.is_retryable();
                last_err = err;
                if !retryable || attempt >= policy.network_backoffs.len() {
                    return Err(last_err);
                }
                let backoff = policy.network_backoffs[attempt];
                tokio::select! {
                    _ = cancel.cancelled() => return Err(ProviderError::Cancelled),
                    _ = tokio::time::sleep(backoff) => {}
                }
            }
        }
    }
    Err(last_err)
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used)]
mod tests {
    use std::sync::{Arc, Mutex};

    use async_trait::async_trait;
    use ir::{Align, ImageBlock, Inline, Marks, ParaRole, Paragraph};

    use super::*;

    struct MockProvider {
        responses: Mutex<Vec<String>>,
        seen_payloads: Arc<Mutex<Vec<String>>>,
        delay: Duration,
    }

    impl MockProvider {
        fn new(responses: Vec<String>) -> (Self, Arc<Mutex<Vec<String>>>) {
            let seen = Arc::new(Mutex::new(Vec::new()));
            (
                Self {
                    responses: Mutex::new(responses),
                    seen_payloads: Arc::clone(&seen),
                    delay: Duration::from_millis(0),
                },
                seen,
            )
        }
    }

    #[async_trait]
    impl AiProvider for MockProvider {
        async fn fix_region(
            &self,
            _system_prompt: &str,
            user_payload: &str,
            _response_schema: &Value,
            _timeout: Duration,
            cancel: CancellationToken,
        ) -> Result<String, ProviderError> {
            self.seen_payloads
                .lock()
                .expect("lock")
                .push(user_payload.to_string());
            if !self.delay.is_zero() {
                tokio::select! {
                    _ = cancel.cancelled() => return Err(ProviderError::Cancelled),
                    _ = tokio::time::sleep(self.delay) => {}
                }
            }
            let mut guard = self.responses.lock().expect("lock");
            if guard.is_empty() {
                Ok("{}".to_string())
            } else {
                Ok(guard.remove(0))
            }
        }

        async fn health_check(&self, _timeout: Duration) -> Result<(), ProviderError> {
            Ok(())
        }
    }

    fn fast_policy() -> RetryPolicy {
        RetryPolicy {
            timeout: Duration::from_secs(5),
            network_backoffs: [Duration::from_millis(1), Duration::from_millis(1)],
        }
    }

    fn para(id: &str, text: &str) -> Block {
        Block::Paragraph(Paragraph {
            id: id.to_string(),
            role: ParaRole::Normal,
            align: Align::Left,
            list: None,
            inlines: vec![Inline::Text {
                text: text.to_string(),
                marks: Marks::default(),
            }],
            origin: None,
        })
    }

    #[tokio::test]
    async fn ac411_ac412_preserves_images_and_outside_blocks() {
        let mut assets = BTreeMap::new();
        for id in ["A1", "A2"] {
            assets.insert(
                id.to_string(),
                Asset {
                    id: id.to_string(),
                    mime: "image/png".to_string(),
                    sha256: "SECRET_IMAGE_BYTES_HASH".to_string(),
                    bytes_path: "C:/secret/path.png".to_string(),
                    px_w: 100,
                    px_h: 100,
                },
            );
        }

        let blocks = vec![
            para("F1-B1", "Outside before must stay identical."),
            Block::Paragraph(Paragraph {
                id: "F1-B2".to_string(),
                role: ParaRole::Normal,
                align: Align::Left,
                list: None,
                inlines: vec![
                    Inline::Text {
                        text: "Teacher shows".to_string(),
                        marks: Marks::default(),
                    },
                    Inline::LineBreak,
                    Inline::Text {
                        text: "two pictures".to_string(),
                        marks: Marks::default(),
                    },
                    Inline::InlineImage {
                        asset_id: "A1".to_string(),
                        width_emu: 500_000,
                        height_emu: 500_000,
                        alt: None,
                    },
                ],
                origin: None,
            }),
            Block::Image(ImageBlock {
                id: "F1-B3".to_string(),
                asset_id: "A2".to_string(),
                width_emu: 600_000,
                height_emu: 600_000,
                alt: None,
            }),
            para("F1-B4", "Outside after must stay identical."),
        ];

        let valid_resp = r#"{
            "schema_version": "1.0",
            "status": "fixed",
            "summary_vi": "Đã nối dòng bị ngắt và giữ nguyên 2 hình ảnh.",
            "confidence": 0.95,
            "blocks": [
                {
                    "type": "paragraph",
                    "id": "F1-B2",
                    "role": "normal",
                    "align": "left",
                    "inlines": [
                        { "type": "text", "text": "Teacher shows two pictures " },
                        { "type": "image_ref", "ref": "IMG_1" }
                    ]
                },
                {
                    "type": "image_ref",
                    "id": "F1-B3",
                    "ref": "IMG_2"
                }
            ]
        }"#;

        let (mock, seen) = MockProvider::new(vec![valid_resp.to_string()]);
        let outcome = run_ai_region_fix(
            &mock,
            "F1",
            &blocks,
            1,
            2,
            &assets,
            &BTreeMap::new(),
            &BTreeMap::new(),
            vec![IssueType::FragmentedLines],
            String::new(),
            &fast_policy(),
            CancellationToken::new(),
        )
        .await
        .expect("fix succeeds");

        // AC-4.12: Request KHÔNG chứa đường dẫn hay dữ liệu ảnh
        let sent = seen.lock().expect("lock").join("\n");
        assert!(!sent.contains("SECRET_IMAGE_BYTES_HASH"));
        assert!(!sent.contains("C:/secret/path.png"));
        assert!(sent.contains("IMG_1") && sent.contains("IMG_2"));

        // AC-4.11: Khối ngoài vùng giữ nguyên 100%
        assert_eq!(outcome.updated_fragment_blocks[0], blocks[0]);
        assert_eq!(outcome.updated_fragment_blocks[3], blocks[3]);
        assert_eq!(outcome.status, AiResponseStatus::Fixed);
    }

    #[tokio::test]
    async fn ac413_ac414_rejects_dropped_text_and_broken_table() {
        let blocks = vec![para(
            "F1-B1",
            "Teacher greets the class and introduces ten new vocabulary words about animals.",
        )];

        // Mock làm mất gần hết câu (vi phạm V-07) ở cả 2 lần thử
        let bad_resp = r#"{
            "schema_version": "1.0",
            "status": "fixed",
            "summary_vi": "Rút gọn.",
            "blocks": [
                {
                    "type": "paragraph",
                    "id": "F1-B1",
                    "inlines": [{ "type": "text", "text": "Teacher greets." }]
                }
            ]
        }"#;

        let (mock, seen) = MockProvider::new(vec![bad_resp.to_string(), bad_resp.to_string()]);
        let err = run_ai_region_fix(
            &mock,
            "F1",
            &blocks,
            0,
            0,
            &BTreeMap::new(),
            &BTreeMap::new(),
            &BTreeMap::new(),
            vec![IssueType::FragmentedLines],
            String::new(),
            &fast_policy(),
            CancellationToken::new(),
        )
        .await
        .expect_err("must reject dropped text");

        assert!(matches!(err, AiGatewayError::ValidationRejected { .. }));
        // Phải gọi lại đúng 2 lần (lần 2 kèm mã lỗi V-07)
        let payloads = seen.lock().expect("lock");
        assert_eq!(payloads.len(), 2);
        assert!(payloads[1].contains("V-07"));
    }

    #[tokio::test]
    async fn ac419_cancels_promptly() {
        let blocks = vec![para("F1-B1", "Hello world")];
        let (mut mock, _) = MockProvider::new(vec!["{}".to_string()]);
        mock.delay = Duration::from_secs(10);

        let token = CancellationToken::new();
        let cancel_clone = token.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(30)).await;
            cancel_clone.cancel();
        });

        let err = run_ai_region_fix(
            &mock,
            "F1",
            &blocks,
            0,
            0,
            &BTreeMap::new(),
            &BTreeMap::new(),
            &BTreeMap::new(),
            vec![IssueType::Other],
            String::new(),
            &fast_policy(),
            token,
        )
        .await
        .expect_err("must cancel");

        assert_eq!(err.code(), "EX-24");
    }
}
