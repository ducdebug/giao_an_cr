import { icons } from './icons';
import { escapeHtml, renderBlocksPreview } from './irRenderer';
import type {
  ExportResult,
  FixResult,
  PreviewResponse,
  RecoverableSessionSummary,
  SettingsView,
} from './types';

export interface ConfirmModalConfig {
  title: string;
  message: string;
  confirmLabel: string;
  cancelLabel: string;
  danger?: boolean;
  onConfirm: () => Promise<void>;
}

export interface ModalRenderContext {
  step: 1 | 2 | 3 | 4;
  pronoun: string;
  pronounCap: string;
  settings: SettingsView | null;
  recoverable: RecoverableSessionSummary | null;
  docGuideFileName: string | null;
  confirmModal: ConfirmModalConfig | null;
  showDiffModal: boolean;
  lastFixResult: FixResult | null;
  preview: PreviewResponse | null;
  showHelp: boolean;
  showSettings: boolean;
  settingsAdvancedOpen: boolean;
  settingsApiKeyDraft: string;
  settingsTestMsg: string | null;
}

export function renderExportSuccessHtml(res: ExportResult, autoOpen: boolean): string {
  return `<div class="export-hero-card">
    <div class="export-check-orb">
      ${icons.checkLg(34)}
    </div>
    <div class="step-eyebrow" style="justify-content:center;color:var(--success-strong);margin-bottom:6px;">HOÀN TẤT XUẤT BẢN · CHUẨN WORD A4</div>
    <h1 class="step-heading" style="margin-bottom:8px;">Đã lưu bài giáo án thành công!</h1>
    <p style="color:var(--ink-secondary);margin:0 0 12px;">File Word đã được kiểm tra cấu trúc chuẩn xác và sẵn sàng mở để chỉnh sửa hoặc in ấn.</p>

    <div class="export-saved-path">
      ${icons.fileDoc(20)}
      <span>${escapeHtml(res.saved_path)}</span>
    </div>

    ${
      res.open_fallback_message
        ? `<div class="warn-text" style="margin:14px auto;justify-content:center;max-width:560px;">${icons.alertTriangle(16)} <span>${escapeHtml(res.open_fallback_message)}</span></div>`
        : ''
    }

    <div style="display:flex;justify-content:center;gap:14px;flex-wrap:wrap;margin:26px 0 18px;">
      <button type="button" class="btn btn-primary btn-xl" id="btn-open-word">
        ${icons.fileDoc(21)} <span>Mở file bằng Word</span>
      </button>
      <button type="button" class="btn btn-xl" id="btn-open-folder">
        ${icons.folderOpen(21)} <span>Mở thư mục chứa file</span>
      </button>
    </div>

    <div style="display:flex;justify-content:center;gap:12px;flex-wrap:wrap;margin-bottom:22px;">
      <button type="button" class="btn btn-nav-prev" id="btn-back-to-edit">
        ${icons.arrowLeft(17)} <span>Quay lại sửa tiếp</span>
      </button>
      <button type="button" class="btn" id="btn-success-new">
        ${icons.plusFile(17)} <span>Làm bài giáo án mới</span>
      </button>
    </div>

    <div style="padding-top:16px;border-top:1px solid var(--border-hairline);display:flex;justify-content:center;">
      <label class="toggle-check-label">
        <input type="checkbox" id="chk-auto-open" ${autoOpen ? 'checked' : ''} />
        <span>Lần sau tự động mở file bằng Word ngay sau khi xuất</span>
      </label>
    </div>
  </div>`;
}

export function renderModalsHtml(ctx: ModalRenderContext): string {
  // 1. Hộp thoại khôi phục phiên dở dang (FR-SE-02)
  if (ctx.recoverable) {
    const r = ctx.recoverable;
    return `<div class="modal-backdrop">
      <div class="modal-card">
        <div class="modal-header">
          <h2>Khôi phục bài đang ghép dở</h2>
        </div>
        <p style="color:var(--ink-secondary);margin-top:0;">
          Lần trước ${ctx.pronoun} đang ghép dở bài <strong>"${escapeHtml(r.output_name)}"</strong>
          (${r.source_count} file nguồn • ${r.fragment_count} phần đã chọn). ${ctx.pronounCap} muốn mở lại để làm tiếp không?
        </p>
        <div class="modal-actions">
          <button type="button" class="btn" id="btn-rec-new">${icons.plusFile(16)} <span>Làm bài mới</span></button>
          <button type="button" class="btn btn-primary" id="btn-rec-resume">${icons.check(16)} <span>Làm tiếp bài cũ</span></button>
        </div>
      </div>
    </div>`;
  }

  // 2. Hộp thoại hướng dẫn chuyển file .doc cũ (FR-1-05)
  if (ctx.docGuideFileName) {
    return `<div class="modal-backdrop">
      <div class="modal-card">
        <div class="modal-header">
          <h2 style="color:var(--danger-strong);display:flex;align-items:center;gap:10px;">
            ${icons.alertTriangle(22)} <span>File Word đời cũ (.doc)</span>
          </h2>
        </div>
        <p style="color:var(--ink-secondary);">
          File <strong>"${escapeHtml(ctx.docGuideFileName)}"</strong> đang ở định dạng Word 97–2003 (.doc) nên cần lưu sang chuẩn <strong>.docx</strong> trước khi ghép:
        </p>
        <div class="form-section-box" style="margin-bottom:0;">
          <ol style="margin:0;padding-left:22px;line-height:1.85;font-weight:600;">
            <li>Mở file này bằng <strong>Microsoft Word</strong> như bình thường.</li>
            <li>Bấm menu <strong>Tệp (File)</strong> → chọn <strong>Lưu thành (Save As)</strong>.</li>
            <li>Ở mục kiểu file, chọn <strong>Tài liệu Word (*.docx)</strong> rồi bấm <strong>Lưu</strong>, sau đó chọn lại file mới nhé.</li>
          </ol>
        </div>
        <div class="modal-actions">
          <button type="button" class="btn btn-primary" id="btn-close-doc-guide">${icons.check(16)} <span>Đã hiểu</span></button>
        </div>
      </div>
    </div>`;
  }

  // 3. Hộp thoại xác nhận chung
  if (ctx.confirmModal) {
    const m = ctx.confirmModal;
    return `<div class="modal-backdrop">
      <div class="modal-card" style="max-width:560px;">
        <div class="modal-header">
          <h2>${escapeHtml(m.title)}</h2>
        </div>
        <p style="color:var(--ink-secondary);margin:0;">${escapeHtml(m.message)}</p>
        <div class="modal-actions">
          <button type="button" class="btn" id="btn-confirm-cancel">${escapeHtml(m.cancelLabel)}</button>
          <button type="button" class="btn ${m.danger ? 'btn-danger' : 'btn-primary'}" id="btn-confirm-ok">${escapeHtml(m.confirmLabel)}</button>
        </div>
      </div>
    </div>`;
  }

  // 4. Hộp thoại So sánh Trước / Sau khi sửa (FR-4-A-11)
  if (ctx.showDiffModal && ctx.lastFixResult && ctx.preview) {
    const beforeHtml = renderBlocksPreview(ctx.lastFixResult.before_blocks, ctx.preview.doc);
    const afterHtml = renderBlocksPreview(ctx.lastFixResult.after_blocks, ctx.preview.doc);
    return `<div class="modal-backdrop">
      <div class="modal-card" style="max-width:1060px;">
        <div class="modal-header">
          <h2 style="display:flex;align-items:center;gap:10px;">
            ${icons.compareDiff(20)} <span>So sánh Trước và Sau khi sửa</span>
          </h2>
        </div>
        <div class="diff-grid">
          <div class="diff-col">
            <div style="font-weight:800;color:var(--danger-strong);margin-bottom:10px;font-size:var(--text-sm);text-transform:uppercase;letter-spacing:0.05em;">
              Trước khi sửa
            </div>
            ${beforeHtml}
          </div>
          <div class="diff-col after">
            <div style="font-weight:800;color:var(--success-strong);margin-bottom:10px;font-size:var(--text-sm);text-transform:uppercase;letter-spacing:0.05em;">
              Sau khi sửa
            </div>
            ${afterHtml}
          </div>
        </div>
        <div class="modal-actions">
          <button type="button" class="btn" id="btn-diff-undo">${icons.undo(16)} <span>Hoàn tác</span></button>
          <button type="button" class="btn btn-primary" id="btn-diff-close">${icons.check(16)} <span>Đóng & Giữ</span></button>
        </div>
      </div>
    </div>`;
  }

  // 5. Hộp thoại Hướng dẫn theo bước (FR-G-05)
  if (ctx.showHelp) {
    const stepTitles: Record<number, string> = {
      1: 'Chọn file giáo án nguồn',
      2: 'Đánh dấu các phần muốn lấy',
      3: 'Sắp xếp thứ tự & Đặt tên file',
      4: 'Xem trước A4, Sửa lỗi & Xuất file Word',
    };
    const guides: Record<number, string> = {
      1: `Bấm nút lớn "Chọn file giáo án" (hoặc kéo thả file từ máy tính) để nạp từ 1 đến 5 file Word (.docx). Các file gốc trên máy luôn được giữ nguyên vẹn 100%. Xong bấm "Tiếp tục".`,
      2: `Chuyển qua lại giữa các file ở thanh thẻ phía trên. Bấm chuột vào đoạn văn hoặc hàng bảng muốn lấy (sẽ sáng nền vàng kèm dấu kiểm). Dùng nút "Chọn cả mục này" hoặc "Chọn cả bảng" để lấy trọn phần nhanh chóng.`,
      3: `Dùng nút Lên / Xuống (hoặc nắm kéo thẻ) để đổi thứ tự các phần, nút Xóa để bỏ bớt (có nút Hoàn tác ở đáy màn hình). Nếu có 2 bảng cùng cột nằm cạnh nhau, ${ctx.pronoun} có thể tích chọn nối liền thành 1 bảng.`,
      4: `Kiểm tra bài giáo án đã được đồng bộ phông chữ, cỡ chữ và căn lề chuẩn A4. Nếu thấy đoạn nào còn lỗi ngắt dòng hoặc vỡ bảng, bấm trực tiếp vào đoạn đó trên trang giấy để Sửa nhanh hoặc Nhờ AI sửa, rồi bấm "Xuất file Word".`,
    };
    return `<div class="modal-backdrop">
      <div class="modal-card" style="max-width:640px;">
        <div class="modal-header">
          <h2 style="display:flex;align-items:center;gap:10px;">
            ${icons.helpCircle(22)} <span>Hướng dẫn Bước ${ctx.step}: ${stepTitles[ctx.step]}</span>
          </h2>
        </div>
        <div class="form-section-box" style="margin-bottom:0;font-size:var(--text-base);line-height:1.7;color:var(--ink-primary);">
          ${escapeHtml(guides[ctx.step])}
        </div>
        <div class="modal-actions">
          <button type="button" class="btn btn-primary" id="btn-close-help">${icons.check(16)} <span>Đã rõ</span></button>
        </div>
      </div>
    </div>`;
  }

  // 6. Màn hình Cài đặt (FR-ST-01..08)
  if (ctx.showSettings && ctx.settings) {
    const cfg = ctx.settings.config;
    return `<div class="modal-backdrop">
      <div class="modal-card" style="max-width:820px;">
        <div class="modal-header">
          <h2 style="display:flex;align-items:center;gap:10px;">
            ${icons.settingsGear(20)} <span>Cài đặt ứng dụng & Định dạng chuẩn</span>
          </h2>
        </div>

        <div class="form-section-box">
          <div class="panel-section-title" style="margin-bottom:14px;">
            <span>01 · Giao diện & Hồ sơ chuẩn hóa trang Word A4</span>
            <button type="button" class="btn btn-sm" id="btn-reset-profile" style="min-height:34px;">
              ${icons.undo(14)} <span>Khôi phục mặc định</span>
            </button>
          </div>

          <div class="form-grid">
            <div class="form-field">
              <label for="set-font-scale">Cỡ chữ giao diện ứng dụng</label>
              <select id="set-font-scale" class="text-input">
                <option value="100" ${cfg.ui_font_scale === 100 ? 'selected' : ''}>Lớn vừa (100%)</option>
                <option value="125" ${cfg.ui_font_scale === 125 ? 'selected' : ''}>Rất lớn (125%)</option>
                <option value="150" ${cfg.ui_font_scale === 150 ? 'selected' : ''}>Cực lớn (150%)</option>
              </select>
            </div>
            <div class="form-field">
              <label for="set-pronoun">Cách xưng hô trong ứng dụng</label>
              <select id="set-pronoun" class="text-input">
                <option value="cô" ${cfg.pronoun === 'cô' ? 'selected' : ''}>cô</option>
                <option value="thầy" ${cfg.pronoun === 'thầy' ? 'selected' : ''}>thầy</option>
                <option value="bạn" ${cfg.pronoun === 'bạn' ? 'selected' : ''}>bạn</option>
              </select>
            </div>
            <div class="form-field">
              <label for="set-author">Tên giáo viên (tác giả file Word)</label>
              <input id="set-author" class="text-input" value="${escapeHtml(cfg.profile.author)}" />
            </div>
            <div class="form-field">
              <label for="set-body-font">Phông chữ chuẩn khi xuất</label>
              <input id="set-body-font" class="text-input" value="${escapeHtml(cfg.profile.body_font)}" />
            </div>
            <div class="form-field">
              <label for="set-body-pt">Cỡ chữ thân bài (pt)</label>
              <input id="set-body-pt" type="number" step="0.5" class="text-input" value="${cfg.profile.body_font_size_pt}" />
            </div>
            <div class="form-field">
              <label for="set-table-pt">Cỡ chữ trong bảng (pt)</label>
              <input id="set-table-pt" type="number" step="0.5" class="text-input" value="${cfg.profile.table_font_size_pt}" />
            </div>
            <div class="form-field">
              <label>Lề Trái / Phải (cm)</label>
              <div class="form-pair">
                <input id="set-m-left" type="number" step="0.1" class="text-input" value="${cfg.profile.margin_left_cm}" title="Lề trái (cm)" />
                <input id="set-m-right" type="number" step="0.1" class="text-input" value="${cfg.profile.margin_right_cm}" title="Lề phải (cm)" />
              </div>
            </div>
            <div class="form-field">
              <label>Lề Trên / Dưới (cm)</label>
              <div class="form-pair">
                <input id="set-m-top" type="number" step="0.1" class="text-input" value="${cfg.profile.margin_top_cm}" title="Lề trên (cm)" />
                <input id="set-m-bottom" type="number" step="0.1" class="text-input" value="${cfg.profile.margin_bottom_cm}" title="Lề dưới (cm)" />
              </div>
            </div>
          </div>

          <div style="margin-top:14px;">
            <label class="toggle-check-label" style="padding-left:0;">
              <input id="set-strip-pb" type="checkbox" ${cfg.profile.strip_page_breaks ? 'checked' : ''} />
              <span>Tự động bỏ dấu ngắt trang thừa giữa các phần ghép</span>
            </label>
          </div>
        </div>

        <div>
          <button type="button" class="btn btn-sm" id="btn-toggle-advanced">
            ${ctx.settingsAdvancedOpen ? icons.chevronUp(15) : icons.chevronDown(15)}
            <span>${ctx.settingsAdvancedOpen ? 'Ẩn mục Nâng cao' : 'Mục Nâng cao (Cấu hình AI & Gói báo lỗi kỹ thuật)'}</span>
          </button>
        </div>

        ${
          ctx.settingsAdvancedOpen
            ? `<div class="form-section-box" style="margin-top:12px;margin-bottom:0;">
                <div class="form-grid">
                  <div class="form-field">
                    <label for="set-ai-provider">Nhà cung cấp AI</label>
                    <select id="set-ai-provider" class="text-input">
                      <option value="gemini" ${cfg.ai_provider === 'gemini' ? 'selected' : ''}>Google Gemini API</option>
                      <option value="openai" ${cfg.ai_provider === 'openai' ? 'selected' : ''}>OpenAI-compatible</option>
                    </select>
                  </div>
                  <div class="form-field">
                    <label for="set-ai-model">Tên Model</label>
                    <input id="set-ai-model" class="text-input" value="${escapeHtml(cfg.ai_model)}" />
                  </div>
                  <div class="form-field">
                    <label for="set-ai-endpoint">Endpoint tùy chỉnh (để trống dùng mặc định)</label>
                    <input id="set-ai-endpoint" class="text-input" value="${escapeHtml(cfg.ai_endpoint)}" />
                  </div>
                  <div class="form-field">
                    <label for="set-ai-limit">Hạn mức gọi AI / ngày (Đã dùng: ${cfg.ai_used_today}/${cfg.ai_daily_limit})</label>
                    <input id="set-ai-limit" type="number" class="text-input" value="${cfg.ai_daily_limit}" />
                  </div>
                </div>

                <div class="form-field" style="margin-top:14px;">
                  <label for="set-api-key">
                    ${icons.key(14)} Khóa kết nối AI (${ctx.settings.has_api_key ? 'Đã lưu bảo mật trong Windows Credential Manager' : 'Chưa thiết lập'})
                  </label>
                  <div class="form-inline-row">
                    <input id="set-api-key" type="password" class="text-input" placeholder="Nhập khóa API mới để cập nhật…" value="${escapeHtml(ctx.settingsApiKeyDraft)}" />
                    <button type="button" class="btn btn-sm" id="btn-save-apikey">Lưu khóa</button>
                    <button type="button" class="btn btn-sm" id="btn-test-ai">Kiểm tra kết nối</button>
                  </div>
                  ${ctx.settingsTestMsg ? `<div style="margin-top:6px;font-weight:700;font-size:var(--text-sm);color:var(--primary);">${escapeHtml(ctx.settingsTestMsg)}</div>` : ''}
                </div>

                <div style="margin-top:16px;padding-top:12px;border-top:1px solid var(--border-hairline);">
                  <button type="button" class="btn btn-sm" id="btn-debug-bundle">
                    ${icons.archiveBox(15)} <span>Xuất gói nhật ký báo lỗi ra Desktop</span>
                  </button>
                </div>
              </div>`
            : ''
        }

        <div class="modal-actions">
          <button type="button" class="btn" id="btn-close-settings">Đóng</button>
          <button type="button" class="btn btn-primary" id="btn-save-settings">${icons.check(16)} <span>Lưu cài đặt</span></button>
        </div>
      </div>
    </div>`;
  }

  return '';
}

export function renderSnackbarHtml(
  snack: { message: string; hasUndo: boolean; durationMs: number } | null,
): string {
  if (!snack) return '';
  return `<div class="snackbar" style="--toast-duration:${snack.durationMs}ms;">
    <span style="flex:1;font-weight:600;">${escapeHtml(snack.message)}</span>
    ${
      snack.hasUndo
        ? `<button type="button" class="btn btn-sm btn-primary" id="btn-snack-undo" style="min-height:38px;padding:6px 14px;">
            ${icons.undo(15)} <span>Hoàn tác</span>
          </button>`
        : ''
    }
    <button type="button" class="btn btn-sm btn-ghost" id="btn-snack-close" style="min-height:34px;padding:4px 8px;color:rgba(255,255,255,0.72);" aria-label="Đóng thông báo">
      ${icons.close(15)}
    </button>
    <div class="snackbar-progress"></div>
  </div>`;
}

export function renderLoadingHtml(message: string | null, cancelable: boolean): string {
  if (!message) return '';
  return `<div class="loading-overlay" role="status" aria-live="polite">
    <div class="loading-card">
      <div class="orbital-spinner"></div>
      <div style="font-size:var(--text-lg);font-weight:800;color:var(--ink-primary);">${escapeHtml(message)}</div>
      ${
        cancelable
          ? `<button type="button" class="btn btn-danger" id="btn-cancel-ai">${icons.close(16)} <span>Hủy yêu cầu</span></button>`
          : ''
      }
    </div>
  </div>`;
}
