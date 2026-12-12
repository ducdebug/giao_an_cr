import './styles.css';
import {
  api,
  listenNativeFileDrop,
  openWordFile,
  pickDirectory,
  pickDocxFiles,
  revealInExplorer,
} from './api';
import { icons } from './icons';
import {
  escapeHtml,
  renderSelectTableBtnContent,
  renderStep2Document,
  renderStep4Preview,
  sourceColor,
} from './irRenderer';
import {
  type ConfirmModalConfig,
  renderExportSuccessHtml,
  renderLoadingHtml,
  renderModalsHtml,
  renderSnackbarHtml,
} from './modals';
import {
  animateExit,
  bindSpotlightSurfaces,
  captureFlipRects,
  playFlipRects,
  triggerMicroPop,
} from './motion';
import type {
  AiAvailability,
  AppConfig,
  ExportResult,
  FixResult,
  FragmentView,
  OutputSpecView,
  PreviewResponse,
  RecoverableSessionSummary,
  SettingsView,
  SourceDocumentView,
  SourceSummary,
  UiError,
} from './types';

type StepNum = 1 | 2 | 3 | 4;
type TransitionMode = 'forward' | 'backward' | 'fade' | 'none';

interface AppState {
  step: StepNum;
  settings: SettingsView | null;
  sources: SourceSummary[];
  activeSourceId: string | null;
  sourceDocs: Record<string, SourceDocumentView>;
  selectionUndoStack: Record<string, string[][]>;
  step2Zoom: number;
  step2LastClickedUnit: string | null;
  step2CommittedSelection: Record<string, string[]>;
  isDraggingStep2: boolean;
  dragSelectMode: boolean;

  fragments: FragmentView[];
  expandedFragments: Set<string>;
  flashFragmentId: string | null;
  draggedFragIdx: number | null;
  outputSpec: OutputSpecView | null;

  preview: PreviewResponse | null;
  step4Zoom: number;
  showOrigins: boolean;
  aiSelectedFragId: string | null;
  aiSelectedBlocks: Set<string>;
  aiLastClickedBlock: string | null;
  aiSelectedIssues: Set<string>;
  aiNote: string;
  aiAvailability: AiAvailability | null;
  lastFixResult: FixResult | null;
  recentlyFixedIds: Set<string>;
  showDiffModal: boolean;
  exportSuccess: ExportResult | null;

  loadingMessage: string | null;
  loadingCancelable: boolean;
  snackbar: { message: string; durationMs: number; undoAction?: () => Promise<void> } | null;
  recoverable: RecoverableSessionSummary | null;
  docGuideFileName: string | null;
  confirmModal: ConfirmModalConfig | null;
  showSettings: boolean;
  settingsAdvancedOpen: boolean;
  settingsApiKeyDraft: string;
  settingsTestMsg: string | null;
  showHelp: boolean;
}

const state: AppState = {
  step: 1,
  settings: null,
  sources: [],
  activeSourceId: null,
  sourceDocs: {},
  selectionUndoStack: {},
  step2Zoom: 100,
  step2LastClickedUnit: null,
  step2CommittedSelection: {},
  isDraggingStep2: false,
  dragSelectMode: true,

  fragments: [],
  expandedFragments: new Set(),
  flashFragmentId: null,
  draggedFragIdx: null,
  outputSpec: null,

  preview: null,
  step4Zoom: 100,
  showOrigins: true,
  aiSelectedFragId: null,
  aiSelectedBlocks: new Set(),
  aiLastClickedBlock: null,
  aiSelectedIssues: new Set(),
  aiNote: '',
  aiAvailability: null,
  lastFixResult: null,
  recentlyFixedIds: new Set(),
  showDiffModal: false,
  exportSuccess: null,

  loadingMessage: null,
  loadingCancelable: false,
  snackbar: null,
  recoverable: null,
  docGuideFileName: null,
  confirmModal: null,
  showSettings: false,
  settingsAdvancedOpen: false,
  settingsApiKeyDraft: '',
  settingsTestMsg: null,
  showHelp: false,
};

let snackbarTimer: number | null = null;
let aiPollTimer: number | null = null;
let outputSpecDebounce: number | null = null;
let shellMounted = false;
let prevFooterCanNext = false;
let suppressStaggerOnce = false;

function pronoun(): string {
  return state.settings?.config.pronoun || 'cô';
}

function pronounCap(): string {
  const p = pronoun();
  return p.charAt(0).toUpperCase() + p.slice(1);
}

function applyFontScale(scale: number): void {
  document.documentElement.style.setProperty('--font-scale', String(scale / 100));
}

function showSnackbar(message: string, undoAction?: () => Promise<void>, durationMs = 10000): void {
  if (snackbarTimer !== null) {
    window.clearTimeout(snackbarTimer);
  }
  state.snackbar = { message, durationMs, undoAction };
  renderOverlays();
  snackbarTimer = window.setTimeout(() => {
    dismissSnackbarAnimated();
  }, durationMs);
}

function dismissSnackbarAnimated(): void {
  if (snackbarTimer !== null) {
    window.clearTimeout(snackbarTimer);
    snackbarTimer = null;
  }
  const bar = document.querySelector<HTMLElement>('#shell-snackbar .snackbar');
  void animateExit(bar, 'is-closing', 190).then(() => {
    state.snackbar = null;
    renderOverlays();
  });
}

function closeModalAnimated(clearStateFn: () => void): void {
  const backdrop = document.querySelector<HTMLElement>('#shell-modals .modal-backdrop');
  void animateExit(backdrop, 'is-closing', 175).then(() => {
    clearStateFn();
    renderOverlays();
  });
}

function handleUiError(err: unknown): void {
  const uiErr = err as UiError;
  if (uiErr?.code === 'EX-01') {
    const match = uiErr.message_vi.match(/'([^']+)'/);
    state.docGuideFileName = match?.[1] ?? 'file.doc';
    renderOverlays();
    return;
  }
  showSnackbar(uiErr?.message_vi || `Có trục trặc nhỏ. Bài của ${pronoun()} vẫn an toàn.`);
}

async function withLoading<T>(
  msg: string,
  fn: () => Promise<T>,
  cancelable = false,
): Promise<T | undefined> {
  state.loadingMessage = msg;
  state.loadingCancelable = cancelable;
  renderOverlays();
  try {
    return await fn();
  } catch (err) {
    handleUiError(err);
    return undefined;
  } finally {
    state.loadingMessage = null;
    state.loadingCancelable = false;
    renderOverlays();
  }
}

/* ==================== KHỞI TẠO & ĐIỀU HƯỚNG BƯỚC ==================== */

async function initApp(): Promise<void> {
  ensureAppShell();
  try {
    state.settings = await api.getSettings();
    applyFontScale(state.settings.config.ui_font_scale);
    state.recoverable = await api.checkRecoverableSession();
    if (!state.recoverable) {
      await api.startNewSession(false);
    }
    await refreshStepData(state.step);
  } catch (err) {
    handleUiError(err);
  }
  renderAll('fade');

  void listenNativeFileDrop(
    (active) => {
      if (state.step !== 1) return;
      const dz = document.getElementById('step1-dropzone');
      if (dz) dz.classList.toggle('drag-over', active);
    },
    (paths) => {
      if (state.step === 1) {
        void addFiles(paths);
      }
    },
  );

  window.addEventListener('mouseup', () => {
    if (state.isDraggingStep2) {
      state.isDraggingStep2 = false;
      void persistStep2Selections();
    }
  });

  window.addEventListener('keydown', (ev) => {
    if (ev.key === 'Escape') {
      if (state.showDiffModal) {
        closeModalAnimated(() => {
          state.showDiffModal = false;
        });
      } else if (state.showHelp) {
        closeModalAnimated(() => {
          state.showHelp = false;
        });
      } else if (state.showSettings) {
        closeModalAnimated(() => {
          state.showSettings = false;
        });
      } else if (state.docGuideFileName) {
        closeModalAnimated(() => {
          state.docGuideFileName = null;
        });
      } else if (state.confirmModal) {
        closeModalAnimated(() => {
          state.confirmModal = null;
        });
      }
      return;
    }

    if (ev.ctrlKey && ev.key.toLowerCase() === 'z') {
      if (state.step === 2) {
        ev.preventDefault();
        void undoStep2Selection();
      } else if (state.step === 4 && state.preview?.can_undo) {
        ev.preventDefault();
        void doUndoEdit();
      }
    } else if (ev.ctrlKey && ev.key.toLowerCase() === 'y' && state.step === 4) {
      if (state.preview?.can_redo) {
        ev.preventDefault();
        void doRedoEdit();
      }
    }
  });
}

function canJumpToStep(target: StepNum): boolean {
  if (target === state.step && !state.exportSuccess) return false;
  if (target === 1) return true;
  if (target === 2) return state.sources.length >= 1;
  if (target === 3) return state.sources.length >= 1 && state.fragments.length >= 1;
  if (target === 4) {
    const specOk =
      !state.outputSpec ||
      Boolean(!state.outputSpec.name_error && state.outputSpec.dir_writable && state.outputSpec.output_name.trim());
    return state.sources.length >= 1 && state.fragments.length >= 1 && specOk;
  }
  return false;
}

async function navigateToStep(target: StepNum): Promise<void> {
  const dir: TransitionMode = target > state.step ? 'forward' : target < state.step ? 'backward' : 'fade';
  const msg =
    target === 4
      ? 'Đang ghép bài và chỉnh lại cho đều, đẹp…'
      : 'Đang chuẩn bị nội dung…';
  await withLoading(msg, () => refreshStepData(target));
  renderAll(dir, true);
}

async function refreshStepData(step: StepNum): Promise<void> {
  stopAiPolling();
  state.step = step;
  state.exportSuccess = null;
  await api.setCurrentStep(step);
  state.sources = await api.listSources();

  if (step === 1) {
    state.fragments = await api.listFragments();
  } else if (step === 2) {
    if (state.sources.length > 0) {
      if (!state.activeSourceId || !state.sources.some((s) => s.id === state.activeSourceId)) {
        state.activeSourceId = state.sources[0].id;
      }
      await loadSourceDoc(state.activeSourceId);
    }
    state.fragments = await api.listFragments();
  } else if (step === 3) {
    state.fragments = await api.listFragments();
    state.outputSpec = await api.getOutputSpec();
  } else if (step === 4) {
    state.preview = await api.composePreview();
    state.aiSelectedBlocks.clear();
    state.aiSelectedFragId = null;
    state.aiAvailability = await api.checkAiAvailability();
    startAiPolling();
  }
}

function startAiPolling(): void {
  stopAiPolling();
  aiPollTimer = window.setInterval(async () => {
    if (state.step !== 4 || state.exportSuccess) return;
    try {
      state.aiAvailability = await api.checkAiAvailability();
      syncStep4AiPanelInPlace();
      syncStep4NetPillInPlace();
    } catch {
      // ignore
    }
  }, 60_000);
}

function stopAiPolling(): void {
  if (aiPollTimer !== null) {
    window.clearInterval(aiPollTimer);
    aiPollTimer = null;
  }
}

async function loadSourceDoc(sourceId: string): Promise<void> {
  const doc = await api.getSourceDocument(sourceId);
  state.sourceDocs[sourceId] = doc;
  state.step2CommittedSelection[sourceId] = [...doc.selected_unit_ids];
  state.step2LastClickedUnit = null;
}

function getActiveDoc(): SourceDocumentView | null {
  if (!state.activeSourceId) return null;
  return state.sourceDocs[state.activeSourceId] ?? null;
}

function listOrderedUnits(doc: SourceDocumentView): string[] {
  const units: string[] = [];
  for (const b of doc.ir.blocks) {
    if (b.type === 'table') {
      const n = b.rows.length;
      let g = 0;
      for (let i = 0; i < n; i++) {
        const nextRow = b.rows[i + 1];
        const nextCont = nextRow !== undefined && nextRow.cells.some((c) => c.v_merge === 'continue');
        if (i === n - 1 || !nextCont) {
          units.push(`${b.id}:G${g}`);
          g++;
        }
      }
    } else {
      units.push(b.id);
    }
  }
  return units;
}

function pushStep2UndoSnapshot(sourceId: string, prev: string[]): void {
  const stack = state.selectionUndoStack[sourceId] ?? [];
  stack.push([...prev]);
  if (stack.length > 25) stack.shift();
  state.selectionUndoStack[sourceId] = stack;
}

async function undoStep2Selection(): Promise<void> {
  const doc = getActiveDoc();
  if (!doc) return;
  const stack = state.selectionUndoStack[doc.id];
  if (!stack || stack.length === 0) return;
  const prev = stack.pop()!;
  doc.selected_unit_ids = prev;
  syncStep2CanvasSelectionInPlace();
  await persistStep2Selections();
}

function computeContiguousGroups(doc: SourceDocumentView, selectedIds: string[]): string[][] {
  const sel = new Set(selectedIds);
  const allUnits = listOrderedUnits(doc);
  const groups: string[][] = [];
  let cur: string[] = [];
  for (const u of allUnits) {
    if (sel.has(u)) {
      cur.push(u);
    } else if (cur.length > 0) {
      groups.push(cur);
      cur = [];
    }
  }
  if (cur.length > 0) groups.push(cur);
  return groups;
}

function wouldDropStep4Edits(doc: SourceDocumentView, nextUnitIds: string[]): boolean {
  const editedFrags = state.fragments.filter((f) => f.source_id === doc.id && f.has_edits);
  if (editedFrags.length === 0) return false;
  const nextGroups = computeContiguousGroups(doc, nextUnitIds).map((g) => g.join('|'));
  const nextGroupSet = new Set(nextGroups);
  return editedFrags.some((f) => !nextGroupSet.has(f.block_ids.join('|')));
}

async function persistStep2Selections(bypassEditWarning = false): Promise<void> {
  const doc = getActiveDoc();
  if (!doc) return;

  if (!bypassEditWarning && wouldDropStep4Edits(doc, doc.selected_unit_ids)) {
    const prevCommitted = [...(state.step2CommittedSelection[doc.id] ?? [])];
    const proposed = [...doc.selected_unit_ids];
    doc.selected_unit_ids = prevCommitted;
    syncStep2CanvasSelectionInPlace();
    state.confirmModal = {
      title: 'Cảnh báo mất phần đã sửa ở Bước 4',
      message:
        'Phần này đã được sửa ở bước Xem & Xuất. Thay đổi lựa chọn sẽ bỏ các chỗ đã sửa trong phần này.',
      confirmLabel: 'Vẫn thay đổi',
      cancelLabel: 'Thôi',
      danger: true,
      onConfirm: async () => {
        state.confirmModal = null;
        renderOverlays();
        doc.selected_unit_ids = proposed;
        syncStep2CanvasSelectionInPlace();
        await persistStep2Selections(true);
      },
    };
    renderOverlays();
    return;
  }

  try {
    state.fragments = await api.setFileSelections(doc.id, doc.selected_unit_ids);
    state.step2CommittedSelection[doc.id] = [...doc.selected_unit_ids];
    state.sources = await api.listSources();
    syncStep2BadgesAndToolbarInPlace();
    renderTopbar();
    renderFooter();
  } catch (err) {
    handleUiError(err);
  }
}

async function addFiles(paths: string[]): Promise<void> {
  if (paths.length === 0) return;
  const res = await withLoading(`Đang đọc file giáo án, ${pronoun()} chờ một chút nhé…`, () =>
    api.addSourceFiles(paths),
  );
  if (!res) return;
  state.sources = res.sources;
  renderAll('none');
  if (res.limit_notice) {
    showSnackbar(res.limit_notice);
  }
  if (res.errors.length > 0) {
    const firstDoc = res.errors.find((e) => e.code === 'EX-01');
    if (firstDoc) {
      handleUiError(firstDoc);
    } else {
      showSnackbar(res.errors[0].message_vi);
    }
  }
}

async function doUndoEdit(): Promise<void> {
  try {
    state.preview = await api.undoEdit();
    state.lastFixResult = null;
    state.recentlyFixedIds.clear();
    renderStage('none');
    renderFooter();
  } catch (err) {
    handleUiError(err);
  }
}

async function doRedoEdit(): Promise<void> {
  try {
    state.preview = await api.redoEdit();
    renderStage('none');
    renderFooter();
  } catch (err) {
    handleUiError(err);
  }
}

async function applyLocalFixNow(): Promise<void> {
  if (!state.aiSelectedFragId || state.aiSelectedBlocks.size === 0) return;
  const issues = Array.from(state.aiSelectedIssues);
  if (issues.length === 0) {
    showSnackbar(`${pronounCap()} hãy bấm chọn ít nhất 1 loại lỗi trước nhé.`);
    return;
  }
  const res = await withLoading('Đang sửa nhanh đoạn đã chọn…', () =>
    api.applyLocalFix(state.aiSelectedFragId!, Array.from(state.aiSelectedBlocks), issues),
  );
  if (!res) return;
  state.preview = res.preview;
  state.lastFixResult = res;
  state.recentlyFixedIds = new Set(res.after_blocks.map((b) => b.id));
  state.aiSelectedBlocks.clear();
  renderStage('none');
  showSnackbar(res.summary_vi);
}

async function requestAiFixNow(): Promise<void> {
  if (!state.aiSelectedFragId || state.aiSelectedBlocks.size === 0) return;
  if (!state.settings?.config.ai_consent_given) {
    state.confirmModal = {
      title: 'Xác nhận lần đầu dùng AI sửa lỗi',
      message: `Khi nhờ AI sửa, chỉ phần chữ của đúng đoạn ${pronoun()} chọn được gửi lên mạng (không gửi hình ảnh, không gửi cả file).`,
      confirmLabel: 'Đồng ý',
      cancelLabel: 'Không dùng AI',
      onConfirm: async () => {
        if (state.settings) {
          state.settings.config.ai_consent_given = true;
          state.settings = await api.saveSettings(state.settings.config);
        }
        state.confirmModal = null;
        renderOverlays();
        await executeAiFixRequest();
      },
    };
    renderOverlays();
    return;
  }
  await executeAiFixRequest();
}

async function executeAiFixRequest(): Promise<void> {
  const fragId = state.aiSelectedFragId;
  const blockIds = Array.from(state.aiSelectedBlocks);
  const issues = Array.from(state.aiSelectedIssues);
  if (!fragId || blockIds.length === 0) return;
  if (issues.length === 0 && !state.aiNote.trim()) {
    showSnackbar(`${pronounCap()} hãy bấm chọn loại lỗi hoặc ghi mô tả ngắn trước nhé.`);
    return;
  }

  const res: FixResult | undefined = await withLoading(
    'Đang nhờ AI sửa chỗ này… (thường mất 10–30 giây)',
    () =>
      api.requestAiFix(
        fragId,
        blockIds,
        issues.length > 0 ? issues : ['other'],
        state.aiNote.trim(),
      ),
    true,
  );
  if (!res) return;
  state.preview = res.preview;
  state.aiAvailability = await api.checkAiAvailability();
  if (res.applied) {
    state.lastFixResult = res;
    state.recentlyFixedIds = new Set(res.after_blocks.map((b) => b.id));
    state.aiSelectedBlocks.clear();
    state.aiSelectedIssues.clear();
    state.aiNote = '';
  } else {
    showSnackbar(`AI cho biết: ${res.summary_vi}`);
  }
  renderStage('none');
}

async function doExportDocx(): Promise<void> {
  const res = await withLoading('Đang tạo và kiểm tra file Word chuẩn A4…', () => api.exportDocx());
  if (!res) return;

  if (state.settings?.config.auto_open_after_export) {
    try {
      await openWordFile(res.saved_path);
      res.auto_opened = true;
    } catch {
      res.open_fallback_message =
        'Máy chưa có Word để mở file. File đã được lưu ở thư mục bên dưới.';
      try {
        await revealInExplorer(res.saved_path);
      } catch {
        // ignore
      }
    }
  }

  state.exportSuccess = res;
  renderAll('fade', true);
}

function startFreshSessionWithConfirm(): void {
  const hasWork = state.sources.length > 0 && !state.exportSuccess;
  if (!hasWork) {
    void (async () => {
      await api.startNewSession(false);
      resetLocalUiState();
      await refreshStepData(1);
      renderAll('fade', true);
    })();
    return;
  }
  state.confirmModal = {
    title: 'Bắt đầu bài giáo án mới?',
    message: `Bài đang ghép dở sẽ được cất gọn trong 7 ngày. ${pronounCap()} muốn bắt đầu làm bài mới không?`,
    confirmLabel: 'Làm bài mới',
    cancelLabel: 'Quay lại bài đang làm',
    onConfirm: async () => {
      state.confirmModal = null;
      renderOverlays();
      await api.startNewSession(true);
      resetLocalUiState();
      await refreshStepData(1);
      renderAll('fade', true);
    },
  };
  renderOverlays();
}

function resetLocalUiState(): void {
  state.sources = [];
  state.activeSourceId = null;
  state.sourceDocs = {};
  state.selectionUndoStack = {};
  state.step2CommittedSelection = {};
  state.fragments = [];
  state.expandedFragments.clear();
  state.preview = null;
  state.aiSelectedBlocks.clear();
  state.aiSelectedFragId = null;
  state.aiSelectedIssues.clear();
  state.aiNote = '';
  state.lastFixResult = null;
  state.recentlyFixedIds.clear();
  state.exportSuccess = null;
}

/* ==================== PERSISTENT APP SHELL & RENDERING ==================== */

function ensureAppShell(): void {
  if (shellMounted) return;
  const root = document.getElementById('app');
  if (!root) return;

  root.innerHTML = `
    <header id="shell-topbar" class="topbar">
      <div class="topbar-row">
        <div class="brand-group">
          <div class="brand-mark">${icons.brandLogo(20)}</div>
          <div class="brand-text-wrap">
            <span class="brand-title">Ghép Giáo Án</span>
            <span class="brand-tag">Chuẩn Word A4</span>
          </div>
        </div>
        <div class="topbar-actions">
          <button type="button" class="btn btn-sm" id="btn-new-session">${icons.plusFile(16)} <span>Làm bài mới</span></button>
          <button type="button" class="btn btn-sm" id="btn-help">${icons.helpCircle(16)} <span>Hướng dẫn</span></button>
          <button type="button" class="btn btn-sm" id="btn-settings">${icons.settingsGear(16)} <span>Cài đặt</span></button>
        </div>
      </div>
      <div class="stepper-shell">
        <div class="stepper-track-bg">
          <div class="stepper-track-fill" id="stepper-track-fill"></div>
        </div>
        <nav class="stepper" id="stepper-nav" aria-label="Tiến trình 4 bước">
          ${([1, 2, 3, 4] as StepNum[])
            .map((n) => {
              const labels: Record<StepNum, string> = {
                1: 'Chọn file giáo án',
                2: 'Chọn phần nội dung',
                3: 'Sắp xếp & Đặt tên',
                4: 'Xem trước & Xuất file',
              };
              return `<button type="button" class="step-pill" data-goto-step="${n}">
                <span class="step-num" data-step-badge="${n}">${n}</span>
                <span class="step-meta">
                  <span class="step-kicker">Bước ${n}</span>
                  <span class="step-label">${labels[n]}</span>
                </span>
              </button>`;
            })
            .join('')}
        </nav>
      </div>
    </header>
    <main id="shell-stage" class="main-content"></main>
    <footer id="shell-footer" class="footer-bar"></footer>
    <div id="shell-modals"></div>
    <div id="shell-snackbar"></div>
    <div id="shell-loading"></div>
  `;

  // Gắn sự kiện cố định cho thanh đầu trang 1 lần duy nhất
  root.querySelector('#btn-new-session')?.addEventListener('click', startFreshSessionWithConfirm);
  root.querySelector('#btn-help')?.addEventListener('click', () => {
    state.showHelp = true;
    renderOverlays();
  });
  root.querySelector('#btn-settings')?.addEventListener('click', async () => {
    state.settings = await api.getSettings();
    state.showSettings = true;
    state.settingsTestMsg = null;
    renderOverlays();
  });
  root.querySelectorAll<HTMLButtonElement>('[data-goto-step]').forEach((btn) => {
    btn.addEventListener('click', () => {
      const target = Number(btn.dataset.gotoStep) as StepNum;
      if (canJumpToStep(target)) {
        void navigateToStep(target);
      }
    });
  });

  shellMounted = true;
}

function renderAll(mode: TransitionMode = 'none', resetScroll = false): void {
  ensureAppShell();
  renderTopbar();
  renderStage(mode, resetScroll);
  renderFooter();
  renderOverlays();
}

/** Cập nhật thanh tiến trình 4 bước tại chỗ để đường kẻ tiến độ trượt mượt không gián đoạn. */
function renderTopbar(): void {
  const fill = document.getElementById('stepper-track-fill');
  if (fill) {
    const progress = state.exportSuccess ? 1 : (state.step - 1) / 3;
    fill.style.setProperty('--step-progress', progress.toFixed(4));
  }

  document.querySelectorAll<HTMLButtonElement>('[data-goto-step]').forEach((pill) => {
    const num = Number(pill.dataset.gotoStep) as StepNum;
    const isDone = num < state.step || (num === 4 && Boolean(state.exportSuccess));
    const isActive = num === state.step && !state.exportSuccess;
    const clickable = canJumpToStep(num);

    pill.classList.toggle('active', isActive);
    pill.classList.toggle('done', isDone);
    pill.classList.toggle('clickable', clickable);
    pill.disabled = !clickable && !isActive;
    if (isActive) {
      pill.setAttribute('aria-current', 'step');
    } else {
      pill.removeAttribute('aria-current');
    }

    const badge = pill.querySelector<HTMLElement>(`[data-step-badge="${num}"]`);
    if (badge) {
      const nextMode = isDone ? 'done' : 'num';
      if (badge.dataset.mode !== nextMode) {
        badge.dataset.mode = nextMode;
        badge.innerHTML = isDone ? icons.check(15) : String(num);
      }
    }
  });
}

function renderStage(mode: TransitionMode = 'none', resetScroll = false): void {
  const stage = document.getElementById('shell-stage');
  if (!stage) return;

  const savedScroll = stage.scrollTop;
  const animCls =
    mode === 'forward'
      ? 'stage-enter-forward'
      : mode === 'backward'
        ? 'stage-enter-backward'
        : mode === 'fade'
          ? 'stage-fade'
          : '';
  const wideCls = state.step === 4 && !state.exportSuccess ? 'wide' : '';

  stage.innerHTML = `<div class="stage-container ${wideCls} ${animCls}">
    ${renderCurrentStepHtml()}
  </div>`;

  if (resetScroll) {
    stage.scrollTop = 0;
  } else {
    stage.scrollTop = savedScroll;
  }

  bindStageEvents(stage);
  bindSpotlightSurfaces(stage);
}

function renderCurrentStepHtml(): string {
  switch (state.step) {
    case 1:
      return renderStep1();
    case 2:
      return renderStep2();
    case 3:
      return renderStep3();
    case 4:
      return renderStep4();
  }
}

/* -------------------- BƯỚC 1 -------------------- */

function renderStep1(): string {
  const full = state.sources.length >= 5;
  const capacityDots = [0, 1, 2, 3, 4]
    .map((i) => `<span class="capacity-dot ${i < state.sources.length ? 'filled' : ''}"></span>`)
    .join('');

  const listHtml =
    state.sources.length === 0
      ? `<div class="file-empty-card">
          <div class="file-empty-left">
            <span class="file-empty-icon">${icons.uploadFile(22)}</span>
            <div>
              <div class="file-empty-title">Chưa có file giáo án nào trong danh sách</div>
              <div class="file-empty-sub">${pronounCap()} có thể chọn 1–5 file cùng lúc để so sánh và chọn phần hay nhất.</div>
            </div>
          </div>
        </div>`
      : `<div class="file-list" id="step1-file-list">
          ${state.sources
            .map((s, idx) => {
              const staggerStyle = suppressStaggerOnce ? 'animation:none;' : `--stagger:${idx};`;
              const warnPill =
                s.warnings.length > 0
                  ? `<span class="file-picked-pill">${icons.alertTriangle(13)} ${s.warnings.length} lưu ý</span>`
                  : `<span class="file-valid-pill">${icons.checkCircle(13)} Hợp lệ</span>`;
              const pickedPill =
                s.selected_fragment_count > 0
                  ? `<span class="file-picked-pill">${icons.check(13)} Đã chọn ${s.selected_fragment_count} phần</span>`
                  : '';
              return `<div class="file-item" data-source-key="${escapeHtml(s.id)}" style="${staggerStyle}">
                <div class="file-meta">
                  <span class="file-color-index" style="border-left:3px solid ${sourceColor(idx)}">${idx + 1}</span>
                  <div class="file-info">
                    <div class="file-name-row">
                      <div class="file-name" title="${escapeHtml(s.original_path)}">${escapeHtml(s.file_name)}</div>
                    </div>
                    <div class="file-submeta">
                      <span>Khoảng ${s.estimated_pages} trang A4 · .DOCX</span>
                      ${pickedPill}
                    </div>
                  </div>
                </div>
                <div class="file-actions">
                  ${warnPill}
                  <button type="button" class="btn btn-sm btn-ghost btn-icon-only" data-move-src="${idx}" data-dir="-1" ${idx === 0 ? 'disabled' : ''} title="Di chuyển lên" aria-label="Di chuyển lên">
                    ${icons.arrowUp(16)}
                  </button>
                  <button type="button" class="btn btn-sm btn-ghost btn-icon-only" data-move-src="${idx}" data-dir="1" ${idx === state.sources.length - 1 ? 'disabled' : ''} title="Di chuyển xuống" aria-label="Di chuyển xuống">
                    ${icons.arrowDown(16)}
                  </button>
                  <button type="button" class="btn btn-sm btn-ghost btn-icon-only" data-remove-src="${escapeHtml(s.id)}" title="Bỏ file này" aria-label="Xóa ${escapeHtml(s.file_name)}">
                    ${icons.trash(16)}
                  </button>
                </div>
              </div>`;
            })
            .join('')}
        </div>`;

  return `<div class="step1-wrap">
    <div class="step-header">
      <div class="step-header-meta">
        <div class="step-eyebrow">BƯỚC 01 / 04 · NGUỒN TƯ LIỆU</div>
        <div class="safe-guarantee-pill" role="status">
          ${icons.shieldCheck(15)}
          <span>File gốc luôn giữ nguyên 100%</span>
        </div>
      </div>
      <h1 class="step-heading">Chọn các file giáo án ${pronoun()} muốn lấy nội dung</h1>
      <p class="step-subtitle">Chọn tối đa 5 file Word (.docx) để nhặt các phần hay nhất ghép thành bài mới.</p>
    </div>

    <div class="dropzone-card">
      <div class="dropzone" id="step1-dropzone">
        <div class="docx-tile-icon" aria-hidden="true">
          ${icons.fileDoc(26)}
          <span class="doc-sheet-badge">.DOCX</span>
        </div>

        <div class="dropzone-cta-group">
          <button type="button" class="btn btn-primary btn-xl" id="btn-pick-files" ${full ? 'disabled' : ''}>
            ${icons.folderOpen(19)}
            <span>Chọn file giáo án</span>
          </button>

          <p class="dropzone-hint">
            ${
              full
                ? 'Đã chọn đủ 5/5 file tối đa cho một bài ghép.'
                : `Hoặc kéo thả trực tiếp file Word (.docx) từ máy tính vào khung này`
            }
          </p>
        </div>

        <div class="capacity-bar">
          <span>Đã nạp ${state.sources.length}/5 file</span>
          <span class="capacity-slots" aria-hidden="true">${capacityDots}</span>
        </div>
      </div>
    </div>

    ${listHtml}
  </div>`;
}

/* -------------------- BƯỚC 2 -------------------- */

function renderStep2(): string {
  const doc = getActiveDoc();
  const selectedSet = new Set(doc?.selected_unit_ids ?? []);
  const canUndoSel = doc ? (state.selectionUndoStack[doc.id]?.length ?? 0) > 0 : false;

  const tabsHtml = state.sources
    .map((s, idx) => {
      const active = s.id === state.activeSourceId ? 'active' : '';
      const shortName = s.file_name.length > 26 ? `${s.file_name.slice(0, 23)}…` : s.file_name;
      const hasCountCls = s.selected_fragment_count > 0 ? 'has-count' : '';
      return `<button type="button" class="tab-btn ${active}" data-tab-src="${escapeHtml(s.id)}" title="${escapeHtml(s.file_name)}">
        <span class="tab-source-dot" style="background:${sourceColor(idx)}"></span>
        <span>${escapeHtml(shortName)}</span>
        <span class="tab-badge ${hasCountCls}" data-tab-badge="${escapeHtml(s.id)}">${s.selected_fragment_count}</span>
      </button>`;
    })
    .join('');

  const contentHtml = doc
    ? renderStep2Document(doc.ir, selectedSet, doc.section_ranges)
    : '<div class="file-empty-card">Đang tải nội dung tài liệu…</div>';

  return `
    <div class="step-header">
      <div class="step-header-meta">
        <div class="step-eyebrow">BƯỚC 02 / 04 · TRÍCH XUẤT NỘI DUNG</div>
      </div>
      <h1 class="step-heading">Bấm vào những phần ${pronoun()} muốn lấy</h1>
    </div>

    <div class="sticky-workspace-bar">
      <div class="tabs-bar">
        <div class="tabs-track">${tabsHtml}</div>
        <div class="zoom-control-group">
          <button type="button" class="btn btn-sm btn-ghost" id="btn-s2-zoom-out" title="Thu nhỏ chữ">
            ${icons.zoomOut(16)} <span>Thu nhỏ</span>
          </button>
          <button type="button" class="btn btn-sm btn-ghost zoom-readout" id="btn-s2-zoom-reset" title="Đặt lại 100%">
            ${state.step2Zoom}%
          </button>
          <button type="button" class="btn btn-sm btn-ghost" id="btn-s2-zoom-in" title="Phóng to chữ">
            ${icons.zoomIn(16)} <span>Phóng to</span>
          </button>
        </div>
      </div>

      <div class="toolbar-inline">
        <div class="toolbar-guide">
          <span>Bấm đoạn văn hoặc hàng bảng để lấy (bấm lại để bỏ). Kéo giữ chuột hoặc giữ <strong>Shift + bấm</strong> để quét chọn nhanh.</span>
        </div>
        <div style="display:flex;gap:12px;flex-wrap:wrap;">
          <button type="button" class="btn btn-sm" id="btn-s2-undo" ${canUndoSel ? '' : 'disabled'}>
            ${icons.undo(16)} <span>Hoàn tác chọn</span>
          </button>
          <button type="button" class="btn btn-sm btn-danger-outline" id="btn-s2-clear" ${selectedSet.size === 0 ? 'disabled' : ''}>
            ${icons.close(15)} <span>Bỏ chọn tất cả trong file này</span>
          </button>
        </div>
      </div>
    </div>

    <div class="doc-canvas-stage">
      <div class="doc-canvas" id="step2-canvas" style="font-size:${state.step2Zoom}%;">
        ${contentHtml}
      </div>
    </div>
  `;
}

/** Đồng bộ trạng thái chọn ngay trên DOM Bước 2 mà không re-render toàn trang hay giật vị trí cuộn. */
function syncStep2CanvasSelectionInPlace(justToggledUid?: string): void {
  const doc = getActiveDoc();
  const canvas = document.getElementById('step2-canvas');
  if (!doc || !canvas) return;

  const sel = new Set(doc.selected_unit_ids);

  canvas.querySelectorAll<HTMLElement>('[data-unit-id]').forEach((el) => {
    const uid = el.dataset.unitId!;
    const isSelected = sel.has(uid);
    el.classList.toggle('selected', isSelected);
    if (justToggledUid && uid === justToggledUid) {
      triggerMicroPop(el, 'just-toggled');
    }
  });

  canvas.querySelectorAll<HTMLButtonElement>('[data-select-table]').forEach((btn) => {
    const tid = btn.dataset.selectTable!;
    const groups = canvas.querySelectorAll<HTMLElement>(`tbody.atomic-group[data-table-id="${CSS.escape(tid)}"]`);
    const allSelected =
      groups.length > 0 && Array.from(groups).every((g) => sel.has(g.dataset.unitId ?? ''));
    const stateFlag = allSelected ? 'all' : 'none';
    if (btn.dataset.selState !== stateFlag) {
      btn.dataset.selState = stateFlag;
      btn.innerHTML = renderSelectTableBtnContent(allSelected);
    }
  });

  const undoBtn = document.querySelector<HTMLButtonElement>('#btn-s2-undo');
  if (undoBtn) {
    undoBtn.disabled = (state.selectionUndoStack[doc.id]?.length ?? 0) === 0;
  }
  const clearBtn = document.querySelector<HTMLButtonElement>('#btn-s2-clear');
  if (clearBtn) {
    clearBtn.disabled = sel.size === 0;
  }
}

function syncStep2BadgesAndToolbarInPlace(): void {
  for (const src of state.sources) {
    const badge = document.querySelector<HTMLElement>(`[data-tab-badge="${CSS.escape(src.id)}"]`);
    if (badge) {
      const nextText = String(src.selected_fragment_count);
      const changed = badge.textContent !== nextText;
      badge.textContent = nextText;
      badge.classList.toggle('has-count', src.selected_fragment_count > 0);
      if (changed) {
        triggerMicroPop(badge, 'badge-pop');
      }
    }
  }
}

/* -------------------- BƯỚC 3 -------------------- */

function renderStep3(): string {
  const sourceIdxMap = new Map<string, number>();
  state.sources.forEach((s, i) => sourceIdxMap.set(s.id, i));

  const cardsHtml = state.fragments
    .map((f, idx) => {
      const color = sourceColor(sourceIdxMap.get(f.source_id) ?? 0);
      const isExpanded = state.expandedFragments.has(f.id);
      const flashCls = state.flashFragmentId === f.id ? 'flash' : '';
      const staggerStyle = suppressStaggerOnce ? 'animation:none;' : `--stagger:${idx};`;

      const joinBar =
        idx > 0 && f.can_join_with_previous
          ? `<label class="join-table-bridge ${f.join_with_previous_table ? 'is-joined' : ''}">
              <input type="checkbox" style="width:20px;height:20px;accent-color:var(--primary-vivid);" data-toggle-join="${escapeHtml(f.id)}" ${f.join_with_previous_table ? 'checked' : ''} />
              ${icons.linkBridge(17)}
              <span>Nối liền thành một bảng với phần ${idx} (cùng cấu trúc cột, tự bỏ hàng tiêu đề trùng)</span>
            </label>`
          : '';

      const headerOpt = f.has_table
        ? `<label class="toggle-check-label">
            <input type="checkbox" data-toggle-header="${escapeHtml(f.id)}" ${f.include_table_header ? 'checked' : ''} />
            <span>Kèm hàng tiêu đề bảng</span>
          </label>`
        : '<span></span>';

      return `${joinBar}
        <div class="fragment-card spotlight-surface ${flashCls}" draggable="false" data-frag-key="${escapeHtml(f.id)}" data-frag-idx="${idx}" style="--frag-accent:${color};${staggerStyle}">
          <div class="fragment-header">
            <div class="fragment-title-group">
              <span class="drag-grip" title="Giữ chuột vào đây để kéo đổi vị trí">${icons.grip(16)}</span>
              <span class="frag-index">${idx + 1}</span>
              <span class="source-badge" style="background:${color}">${icons.fileDoc(14)} <span>${escapeHtml(f.source_name)}</span></span>
              <span class="kind-pill">${escapeHtml(f.content_kind)}</span>
              ${f.has_edits ? `<span class="edited-pill">${icons.check(13)} Đã sửa ở Bước 4</span>` : ''}
            </div>
            <div style="display:flex;gap:10px;flex-wrap:wrap;">
              <button type="button" class="btn btn-sm" data-frag-up="${idx}" ${idx === 0 ? 'disabled' : ''}>
                ${icons.arrowUp(15)} <span>Lên</span>
              </button>
              <button type="button" class="btn btn-sm" data-frag-down="${idx}" ${idx === state.fragments.length - 1 ? 'disabled' : ''}>
                ${icons.arrowDown(15)} <span>Xuống</span>
              </button>
              <button type="button" class="btn btn-sm btn-danger-outline" data-frag-del="${escapeHtml(f.id)}">
                ${icons.trash(15)} <span>Xóa</span>
              </button>
            </div>
          </div>
          <div class="fragment-preview-box ${isExpanded ? 'expanded' : ''}">${escapeHtml(isExpanded ? f.full_text : f.preview_text)}</div>
          <div class="fragment-footer">
            ${headerOpt}
            <button type="button" class="btn btn-sm btn-ghost" data-frag-expand="${escapeHtml(f.id)}">
              ${isExpanded ? `${icons.chevronUp(15)} <span>Thu gọn</span>` : `${icons.chevronDown(15)} <span>Xem đầy đủ</span>`}
            </button>
          </div>
        </div>`;
    })
    .join('');

  const spec = state.outputSpec;
  return `<div class="step3-wrap">
    <div class="step-header">
      <div class="step-header-meta">
        <div class="step-eyebrow">BƯỚC 03 / 04 · BỐ CỤC BÀI GIÁO ÁN</div>
      </div>
      <h1 class="step-heading">Sắp xếp thứ tự các phần & Đặt tên file kết quả</h1>
      <p class="step-subtitle">Dùng nút Lên / Xuống (hoặc kéo thả thẻ) để đổi thứ tự trước khi ghép thành bài hoàn chỉnh.</p>
    </div>

    ${
      cardsHtml
        ? `<div class="fragment-list" id="step3-frag-list">${cardsHtml}</div>`
        : `<div class="warn-text">${icons.alertTriangle(17)} <span>Chưa còn phần nào. ${pronounCap()} quay lại Bước 2 để chọn thêm nội dung nhé.</span></div>`
    }

    <div class="output-spec-box spotlight-surface">
      <div class="output-spec-header">
        ${icons.fileDoc(20)}
        <span>Thông tin file Word xuất ra</span>
      </div>
      <div class="input-row">
        <label for="output-name-input" style="font-weight:800;min-width:130px;">Tên file mới:</label>
        <div class="input-with-suffix ${spec?.name_error ? 'has-error' : ''}" id="output-name-wrap">
          <input id="output-name-input" type="text" value="${escapeHtml(spec?.output_name ?? '')}" placeholder="Nhập tên bài giáo án…" />
          <span class="docx-suffix-tag">.docx</span>
        </div>
      </div>
      <div id="output-spec-feedback">
        ${renderOutputSpecFeedbackHtml(spec)}
      </div>
      <div class="input-row">
        <span style="font-weight:800;min-width:130px;">Thư mục lưu:</span>
        <div class="folder-path-pill">
          ${icons.folderOpen(18)}
          <span>${escapeHtml(spec?.output_dir ?? '')}</span>
        </div>
        <button type="button" class="btn" id="btn-pick-output-dir">
          ${icons.folderOpen(17)} <span>Chọn nơi khác…</span>
        </button>
      </div>
      ${
        spec && !spec.dir_writable
          ? `<div class="error-text">${icons.alertTriangle(16)} <span>Máy không lưu được vào thư mục này. ${pronounCap()} bấm "Chọn nơi khác…" nhé.</span></div>`
          : ''
      }
    </div>
  </div>`;
}

function renderOutputSpecFeedbackHtml(spec: OutputSpecView | null): string {
  if (!spec) return '';
  let html = '';
  if (spec.name_error) {
    html += `<div class="error-text">${icons.alertTriangle(16)} <span>${escapeHtml(spec.name_error)}</span></div>`;
  }
  if (spec.duplicate_warning) {
    html += `<div class="warn-text">${icons.alertTriangle(16)} <span>${escapeHtml(spec.duplicate_warning)}</span></div>`;
  }
  return html;
}

/* -------------------- BƯỚC 4 -------------------- */

const ISSUE_DEFS = [
  { key: 'fragmented_lines', label: 'Chữ bị ngắt dòng vụn', offline: true },
  { key: 'broken_list', label: 'Số thứ tự / gạch đầu dòng sai', offline: true },
  { key: 'messy_spacing', label: 'Khoảng cách, thụt lề lộn xộn', offline: true },
  { key: 'broken_table', label: 'Bảng bị vỡ / lệch cột', offline: false },
  { key: 'broken_textbox_or_equation', label: 'Khung chữ / công thức bị vỡ', offline: false },
  { key: 'garbled_font', label: 'Phiên âm / chữ bị lỗi font', offline: false },
];

function renderNetPillHtml(avail: AiAvailability | null): string {
  return avail?.online
    ? '<span class="net-pill online"><span class="net-dot"></span><span>Có mạng</span></span>'
    : '<span class="net-pill offline"><span class="net-dot"></span><span>Không có mạng</span></span>';
}

function renderStep4AiPanelInnerHtml(): string {
  const avail = state.aiAvailability;
  const aiReady = Boolean(avail?.online && avail?.has_api_key && (avail?.remaining_quota ?? 0) > 0);
  const hasOfflineFix = Array.from(state.aiSelectedIssues).some((k) =>
    ['fragmented_lines', 'broken_list', 'messy_spacing'].includes(k),
  );

  const header = `<div class="ai-panel-header">
    <div class="ai-panel-icon">${icons.sparkles(18)}</div>
    <div>
      <h3 style="margin:0;font-size:var(--text-lg);">Trạm sửa lỗi nhanh</h3>
      <div style="font-size:var(--text-xs);color:var(--ink-tertiary);font-weight:600;">Sửa tức thì hoặc nhờ AI chỉnh cục bộ</div>
    </div>
  </div>`;

  if (state.aiSelectedBlocks.size === 0) {
    return `${header}
      <div class="ai-empty-guide">
        Nếu thấy đoạn nào bị vỡ bảng, ngắt dòng vụn hay sai gạch đầu dòng, ${pronoun()} hãy <strong>bấm trực tiếp vào đoạn đó trên tờ giấy A4</strong> ở giữa (giữ <strong>Shift + bấm</strong> để chọn nhiều đoạn liên tiếp).
      </div>`;
  }

  return `${header}
    <div class="ai-selection-bar">
      <span>Đã chọn ${state.aiSelectedBlocks.size} khối để sửa</span>
      <button type="button" class="btn btn-sm" id="btn-clear-ai-sel" style="min-height:34px;padding:4px 10px;">
        ${icons.close(14)} <span>Bỏ chọn</span>
      </button>
    </div>

    <div>
      ${ISSUE_DEFS.map((it) => {
        const active = state.aiSelectedIssues.has(it.key);
        return `<button type="button" class="issue-chip ${active ? 'active' : ''}" data-issue-key="${it.key}">
          <span style="display:inline-flex;align-items:center;gap:8px;">
            ${active ? icons.check(15) : '<span style="width:15px;height:15px;border:1.5px solid var(--border-strong);border-radius:4px;display:inline-block;"></span>'}
            <span>${it.label}</span>
          </span>
          ${it.offline ? '<span class="issue-offline-tag">Offline</span>' : ''}
        </button>`;
      }).join('')}
    </div>

    <div style="margin:12px 0;">
      <label for="ai-note-input" style="font-size:var(--text-sm);font-weight:700;color:var(--ink-secondary);">Mô tả thêm (nếu muốn):</label>
      <input id="ai-note-input" class="text-input" style="width:100%;min-width:0;margin-top:6px;" maxlength="300" placeholder="Ví dụ: ghép lại thành bảng 3 cột" value="${escapeHtml(state.aiNote)}" />
    </div>

    <div style="display:flex;flex-direction:column;gap:10px;">
      ${
        hasOfflineFix
          ? `<button type="button" class="btn btn-success" id="btn-local-fix" style="width:100%;">
              ${icons.bolt(17)} <span>Sửa nhanh (không cần mạng)</span>
            </button>`
          : ''
      }
      <button type="button" class="btn btn-primary" id="btn-ai-fix" style="width:100%;" ${aiReady ? '' : 'disabled'} title="${escapeHtml(avail?.reason_vi ?? '')}">
        ${icons.sparkles(17)}
        <span>Nhờ AI sửa${aiReady && avail ? ` (còn ${avail.remaining_quota} lượt)` : ''}</span>
      </button>
      ${!aiReady && avail?.reason_vi ? `<div class="warn-text">${icons.alertTriangle(15)} <span>${escapeHtml(avail.reason_vi)}</span></div>` : ''}
      ${
        state.aiSelectedFragId
          ? `<button type="button" class="btn btn-sm" id="btn-revert-frag" style="width:100%;">
              ${icons.undo(15)} <span>Khôi phục phần này về như mới ghép</span>
            </button>`
          : ''
      }
    </div>`;
}

function renderStep4(): string {
  if (state.exportSuccess) {
    const autoOpen = state.settings?.config.auto_open_after_export ?? true;
    return renderExportSuccessHtml(state.exportSuccess, autoOpen);
  }
  const preview = state.preview;
  if (!preview) {
    return '<div class="file-empty-card">Đang ghép và chuẩn hóa bài giáo án chuẩn A4…</div>';
  }

  const sourceIdxMap = new Map<string, number>();
  state.sources.forEach((s, i) => sourceIdxMap.set(s.id, i));

  const navItems = preview.fragment_ranges
    .map((r, idx) => {
      const color = sourceColor(sourceIdxMap.get(r.source_id) ?? idx);
      return `<button type="button" class="outline-item-btn" data-scroll-frag="${escapeHtml(r.fragment_id)}">
        <span class="outline-color-bar" style="background:${color}"></span>
        <span style="overflow:hidden;text-overflow:ellipsis;white-space:nowrap;">${idx + 1}. ${escapeHtml(r.source_name)}</span>
      </button>`;
    })
    .join('');

  const warningNavHtml =
    preview.warnings.length > 0
      ? `<div style="margin-top:14px;padding-top:14px;border-top:1px solid var(--border-hairline);">
          <div class="panel-section-title" style="color:var(--warn-text);">
            <span>Điểm cần chú ý (${preview.warnings.length})</span>
          </div>
          ${preview.warnings
            .slice(0, 6)
            .map(
              (w) => `<button type="button" class="outline-item-btn" style="background:var(--warn-bg);color:var(--warn-text);" data-scroll-warn="${escapeHtml(w.block_id)}">
                ${icons.alertTriangle(15)}
                <span style="overflow:hidden;text-overflow:ellipsis;white-space:nowrap;">${escapeHtml(w.message_vi)}</span>
              </button>`,
            )
            .join('')}
        </div>`
      : `<div style="margin-top:14px;padding-top:14px;border-top:1px solid var(--border-hairline);display:flex;align-items:center;gap:8px;font-size:var(--text-sm);font-weight:700;color:var(--success-strong);">
          ${icons.check(16)} <span>Định dạng sạch, không thấy lỗi rõ rệt</span>
        </div>`;

  const pageHtml = renderStep4Preview(
    preview.doc,
    preview.fragment_ranges,
    preview.warnings,
    sourceIdxMap,
    state.showOrigins,
    state.aiSelectedBlocks,
    state.recentlyFixedIds,
  );

  const fixBanner =
    state.lastFixResult?.applied
      ? `<div class="fix-result-banner">
          <div style="display:flex;align-items:center;gap:10px;">
            <span style="color:var(--success-strong);">${icons.check(20)}</span>
            <div><strong>Đã sửa xong:</strong> ${escapeHtml(state.lastFixResult.summary_vi)}</div>
          </div>
          <div style="display:flex;gap:10px;flex-wrap:wrap;">
            <button type="button" class="btn btn-sm" id="btn-fix-undo">${icons.undo(15)} <span>Hoàn tác</span></button>
            <button type="button" class="btn btn-sm" id="btn-fix-diff">${icons.compareDiff(15)} <span>Xem trước/sau</span></button>
            <button type="button" class="btn btn-sm btn-success" id="btn-fix-keep">${icons.check(15)} <span>Giữ kết quả</span></button>
          </div>
        </div>`
      : '';

  return `
    <div class="step4-toolbar">
      <div class="step4-tools-left">
        <button type="button" class="btn btn-sm" id="btn-s4-undo" ${preview.can_undo ? '' : 'disabled'} title="${escapeHtml(preview.undo_description ?? 'Hoàn tác (Ctrl+Z)')}">
          ${icons.undo(16)} <span>Hoàn tác</span>
        </button>
        <button type="button" class="btn btn-sm" id="btn-s4-redo" ${preview.can_redo ? '' : 'disabled'} title="${escapeHtml(preview.redo_description ?? 'Làm lại (Ctrl+Y)')}">
          ${icons.redo(16)} <span>Làm lại</span>
        </button>
        <span class="tool-divider"></span>
        <div class="zoom-control-group">
          <button type="button" class="btn btn-sm btn-ghost" id="btn-s4-zoom-out" title="Thu nhỏ trang">${icons.zoomOut(16)}</button>
          <button type="button" class="btn btn-sm btn-ghost zoom-readout" id="btn-s4-zoom-reset" title="Đặt lại 100%">${state.step4Zoom}%</button>
          <button type="button" class="btn btn-sm btn-ghost" id="btn-s4-zoom-in" title="Phóng to trang">${icons.zoomIn(16)}</button>
        </div>
        <span class="tool-divider"></span>
        <label class="toggle-check-label">
          <input type="checkbox" id="chk-show-origins" ${state.showOrigins ? 'checked' : ''} />
          <span>Hiện nguồn gốc từng phần</span>
        </label>
      </div>
      <div class="step4-tools-right">
        <span class="footer-status-pill">${icons.fileDoc(15)} <span>Ước tính ~${preview.estimated_pages} trang A4</span></span>
        <span id="step4-net-slot">${renderNetPillHtml(state.aiAvailability)}</span>
      </div>
    </div>

    ${fixBanner}

    <div class="step4-layout">
      <aside class="step4-nav">
        <div class="panel-section-title">
          <span>Dàn ý bài ghép</span>
          <span>${preview.fragment_ranges.length} phần</span>
        </div>
        ${navItems}
        ${warningNavHtml}
      </aside>

      <section class="a4-desk">
        <div class="a4-ruler" aria-hidden="true"></div>
        <div class="a4-page" id="step4-a4-page" style="font-size:${Math.round((14 * state.step4Zoom) / 100)}pt;">
          ${pageHtml}
        </div>
      </section>

      <aside class="ai-panel" id="step4-ai-panel">
        ${renderStep4AiPanelInnerHtml()}
      </aside>
    </div>
  `;
}

function syncStep4A4SelectionInPlace(): void {
  const page = document.getElementById('step4-a4-page');
  if (!page) return;
  page.querySelectorAll<HTMLElement>('[data-preview-block-id]').forEach((el) => {
    const bid = el.dataset.previewBlockId!;
    const isAiSel = state.aiSelectedBlocks.has(bid);
    const isFixed = !isAiSel && state.recentlyFixedIds.has(bid);
    el.classList.toggle('ai-selected', isAiSel);
    el.classList.toggle('ai-fixed', isFixed);
  });
}

function syncStep4AiPanelInPlace(): void {
  const panel = document.getElementById('step4-ai-panel');
  if (!panel) return;
  panel.innerHTML = renderStep4AiPanelInnerHtml();
  bindStep4AiPanelEvents(panel);
}

function syncStep4NetPillInPlace(): void {
  const slot = document.getElementById('step4-net-slot');
  if (slot) {
    slot.innerHTML = renderNetPillHtml(state.aiAvailability);
  }
}

/* -------------------- FOOTER & OVERLAYS -------------------- */

function renderFooter(): void {
  const footer = document.getElementById('shell-footer');
  if (!footer) return;

  if (state.step === 4 && state.exportSuccess) {
    footer.style.display = 'none';
    return;
  }
  footer.style.display = '';

  let canNext = false;
  let hintText = '';
  let hasErrorHint = false;
  let leftStatus = '';

  if (state.step === 1) {
    canNext = state.sources.length >= 1;
    hintText = canNext
      ? 'Sẵn sàng chuyển sang bước chọn phần nội dung'
      : 'Chọn ít nhất 1 file giáo án (.docx) để tiếp tục';
    leftStatus = `Đã chọn ${state.sources.length}/5 file`;
  } else if (state.step === 2) {
    canNext = state.fragments.length >= 1;
    hintText = canNext
      ? 'Sẵn sàng chuyển sang bước sắp xếp & đặt tên'
      : 'Chọn ít nhất 1 phần nội dung để tiếp tục';
    leftStatus = `Tổng cộng đã chọn: ${state.fragments.length} phần`;
  } else if (state.step === 3) {
    const spec = state.outputSpec;
    canNext =
      state.fragments.length >= 1 &&
      Boolean(spec && !spec.name_error && spec.dir_writable && spec.output_name.trim());
    if (!canNext) {
      hasErrorHint = Boolean(spec?.name_error || (spec && !spec.dir_writable));
      hintText = spec?.name_error || 'Kiểm tra lại tên file và thư mục lưu';
    } else {
      hintText = 'Sẵn sàng xem trước A4 & xuất file Word';
    }
    leftStatus = `Sẵn sàng ghép ${state.fragments.length} phần`;
  } else if (state.step === 4) {
    canNext = Boolean(state.preview);
    hintText = 'Kiểm tra xong, bấm nút bên phải để xuất file Word';
    leftStatus = state.preview
      ? `Khoảng ${state.preview.estimated_pages} trang A4`
      : 'Đang chuẩn bị bản xem trước';
  }

  const justUnlocked = !prevFooterCanNext && canNext;
  prevFooterCanNext = canNext;
  const unlockCls = justUnlocked ? 'btn-unlock-pop' : '';

  const backBtn =
    state.step > 1
      ? `<button type="button" class="btn btn-nav-prev" id="btn-prev-step">${icons.arrowLeft(16)} <span>Quay lại</span></button>`
      : '';

  const nextBtn =
    state.step < 4
      ? `<button type="button" class="btn btn-primary btn-nav-next ${unlockCls}" id="btn-next-step" ${canNext ? '' : 'disabled'}>
          <span>Tiếp tục</span> ${icons.arrowRight(16)}
        </button>`
      : `<button type="button" class="btn btn-primary ${unlockCls}" id="btn-export-docx" ${canNext ? '' : 'disabled'}>
          ${icons.downloadWord(17)} <span>Xuất file Word</span>
        </button>`;

  const rightHintHtml = hintText
    ? hasErrorHint
      ? `<div class="disabled-hint">${icons.alertTriangle(14)} <span>${escapeHtml(hintText)}</span></div>`
      : `<span class="footer-hint-text">${escapeHtml(hintText)}</span>`
    : '';

  footer.innerHTML = `
    <div class="footer-inner">
      <div class="footer-left">
        ${backBtn}
        <span class="footer-status-pill">
          <span class="status-dot ${canNext ? 'ready' : ''}" aria-hidden="true"></span>
          <span>${escapeHtml(leftStatus)}</span>
        </span>
      </div>
      <div class="footer-right">
        ${rightHintHtml}
        ${nextBtn}
      </div>
    </div>
  `;

  footer.querySelector('#btn-prev-step')?.addEventListener('click', () => {
    if (state.step > 1) {
      void navigateToStep((state.step - 1) as StepNum);
    }
  });
  footer.querySelector('#btn-next-step')?.addEventListener('click', () => {
    if (state.step < 4) {
      void navigateToStep((state.step + 1) as StepNum);
    }
  });
  footer.querySelector('#btn-export-docx')?.addEventListener('click', () => void doExportDocx());
}

function renderOverlays(): void {
  const modalsSlot = document.getElementById('shell-modals');
  if (modalsSlot) {
    modalsSlot.innerHTML = renderModalsHtml({
      step: state.step,
      pronoun: pronoun(),
      pronounCap: pronounCap(),
      settings: state.settings,
      recoverable: state.recoverable,
      docGuideFileName: state.docGuideFileName,
      confirmModal: state.confirmModal,
      showDiffModal: state.showDiffModal,
      lastFixResult: state.lastFixResult,
      preview: state.preview,
      showHelp: state.showHelp,
      showSettings: state.showSettings,
      settingsAdvancedOpen: state.settingsAdvancedOpen,
      settingsApiKeyDraft: state.settingsApiKeyDraft,
      settingsTestMsg: state.settingsTestMsg,
    });
    bindModalEvents(modalsSlot);
  }

  const snackSlot = document.getElementById('shell-snackbar');
  if (snackSlot) {
    snackSlot.innerHTML = renderSnackbarHtml(
      state.snackbar
        ? {
            message: state.snackbar.message,
            hasUndo: Boolean(state.snackbar.undoAction),
            durationMs: state.snackbar.durationMs,
          }
        : null,
    );
    snackSlot.querySelector('#btn-snack-undo')?.addEventListener('click', () => {
      const fn = state.snackbar?.undoAction;
      state.snackbar = null;
      renderOverlays();
      if (fn) void fn();
    });
    snackSlot.querySelector('#btn-snack-close')?.addEventListener('click', () => {
      dismissSnackbarAnimated();
    });
  }

  const loadingSlot = document.getElementById('shell-loading');
  if (loadingSlot) {
    loadingSlot.innerHTML = renderLoadingHtml(state.loadingMessage, state.loadingCancelable);
    loadingSlot.querySelector('#btn-cancel-ai')?.addEventListener('click', () => {
      void api.cancelAiFix();
    });
  }
}

/* ==================== SỰ KIỆN TRÊN SÂN KHẤU & MODALS ==================== */

function bindStageEvents(stage: HTMLElement): void {
  // ---------- Bước 1 ----------
  stage.querySelector('#btn-pick-files')?.addEventListener('click', async () => {
    const paths = await pickDocxFiles(state.settings?.config.last_open_dir);
    await addFiles(paths);
  });

  const dropzone = stage.querySelector('#step1-dropzone');
  dropzone?.addEventListener('dragover', (ev) => {
    ev.preventDefault();
    dropzone.classList.add('drag-over');
  });
  dropzone?.addEventListener('dragleave', () => dropzone.classList.remove('drag-over'));
  dropzone?.addEventListener('drop', (ev) => {
    ev.preventDefault();
    dropzone.classList.remove('drag-over');
    const dt = (ev as DragEvent).dataTransfer;
    if (!dt) return;
    const paths: string[] = [];
    for (const file of Array.from(dt.files)) {
      const p = (file as unknown as { path?: string }).path;
      if (p) paths.push(p);
    }
    if (paths.length > 0) void addFiles(paths);
  });

  stage.querySelectorAll<HTMLButtonElement>('[data-remove-src]').forEach((btn) => {
    btn.addEventListener('click', () => {
      const sid = btn.dataset.removeSrc!;
      const src = state.sources.find((s) => s.id === sid);
      const cardEl = btn.closest<HTMLElement>('.file-item');

      const executeRemove = async () => {
        await animateExit(cardEl, 'is-removing', 190);
        const listEl = document.getElementById('step1-file-list');
        const before = captureFlipRects(listEl, '.file-item', 'data-source-key');
        state.sources = await api.removeSourceFile(sid);
        delete state.sourceDocs[sid];
        suppressStaggerOnce = true;
        renderAll('none');
        suppressStaggerOnce = false;
        playFlipRects(document.getElementById('step1-file-list'), '.file-item', 'data-source-key', before);
      };

      if (src && src.selected_fragment_count > 0) {
        state.confirmModal = {
          title: 'Xác nhận bỏ file giáo án',
          message: `File này đang có ${src.selected_fragment_count} phần đã chọn. Bỏ file thì các phần đó cũng bị bỏ. ${pronounCap()} có chắc không?`,
          confirmLabel: 'Bỏ file',
          cancelLabel: 'Giữ lại',
          danger: true,
          onConfirm: async () => {
            state.confirmModal = null;
            renderOverlays();
            await executeRemove();
          },
        };
        renderOverlays();
      } else {
        void executeRemove();
      }
    });
  });

  stage.querySelectorAll<HTMLButtonElement>('[data-move-src]').forEach((btn) => {
    btn.addEventListener('click', async () => {
      const idx = Number(btn.dataset.moveSrc);
      const dir = Number(btn.dataset.dir);
      const movedId = state.sources[idx]?.id ?? null;
      const listEl = document.getElementById('step1-file-list');
      const before = captureFlipRects(listEl, '.file-item', 'data-source-key');

      state.sources = await api.reorderSourceFile(idx, idx + dir);
      suppressStaggerOnce = true;
      renderStage('none');
      suppressStaggerOnce = false;
      playFlipRects(
        document.getElementById('step1-file-list'),
        '.file-item',
        'data-source-key',
        before,
        movedId,
      );
    });
  });

  // ---------- Bước 2 ----------
  stage.querySelectorAll<HTMLButtonElement>('[data-tab-src]').forEach((btn) => {
    btn.addEventListener('click', async () => {
      const nextId = btn.dataset.tabSrc!;
      if (nextId === state.activeSourceId) return;
      state.activeSourceId = nextId;
      await loadSourceDoc(state.activeSourceId);
      renderStage('fade', true);
    });
  });

  const applyStep2Zoom = (nextZoom: number) => {
    state.step2Zoom = Math.max(100, Math.min(200, nextZoom));
    const canvas = document.getElementById('step2-canvas');
    const readout = document.getElementById('btn-s2-zoom-reset');
    if (canvas) canvas.style.fontSize = `${state.step2Zoom}%`;
    if (readout) readout.textContent = `${state.step2Zoom}%`;
  };
  stage.querySelector('#btn-s2-zoom-out')?.addEventListener('click', () => applyStep2Zoom(state.step2Zoom - 25));
  stage.querySelector('#btn-s2-zoom-in')?.addEventListener('click', () => applyStep2Zoom(state.step2Zoom + 25));
  stage.querySelector('#btn-s2-zoom-reset')?.addEventListener('click', () => applyStep2Zoom(100));

  stage.querySelector('#btn-s2-undo')?.addEventListener('click', () => void undoStep2Selection());
  stage.querySelector('#btn-s2-clear')?.addEventListener('click', () => {
    const doc = getActiveDoc();
    if (!doc) return;
    pushStep2UndoSnapshot(doc.id, doc.selected_unit_ids);
    doc.selected_unit_ids = [];
    syncStep2CanvasSelectionInPlace();
    void persistStep2Selections();
  });

  stage.querySelectorAll<HTMLButtonElement>('[data-select-table]').forEach((btn) => {
    btn.addEventListener('click', (ev) => {
      ev.stopPropagation();
      const doc = getActiveDoc();
      if (!doc) return;
      const tid = btn.dataset.selectTable!;
      const tableUnits = listOrderedUnits(doc).filter((u) => u.startsWith(`${tid}:G`));
      const sel = new Set(doc.selected_unit_ids);
      const allSel = tableUnits.every((u) => sel.has(u));
      pushStep2UndoSnapshot(doc.id, doc.selected_unit_ids);
      for (const u of tableUnits) {
        if (allSel) sel.delete(u);
        else sel.add(u);
      }
      doc.selected_unit_ids = Array.from(sel);
      syncStep2CanvasSelectionInPlace();
      void persistStep2Selections();
    });
  });

  stage.querySelectorAll<HTMLButtonElement>('[data-select-section]').forEach((btn) => {
    btn.addEventListener('click', (ev) => {
      ev.stopPropagation();
      const doc = getActiveDoc();
      if (!doc) return;
      const headingId = btn.dataset.selectSection!;
      const range = doc.section_ranges[headingId] ?? [];
      const sel = new Set(doc.selected_unit_ids);
      pushStep2UndoSnapshot(doc.id, doc.selected_unit_ids);
      for (const u of range) sel.add(u);
      doc.selected_unit_ids = Array.from(sel);
      syncStep2CanvasSelectionInPlace(headingId);
      void persistStep2Selections();
    });
  });

  stage.querySelectorAll<HTMLElement>('#step2-canvas [data-unit-id]').forEach((el) => {
    el.addEventListener('mousedown', (ev) => {
      if (ev.button !== 0) return;
      if ((ev.target as HTMLElement).closest('button')) return;
      const doc = getActiveDoc();
      if (!doc) return;
      const uid = el.dataset.unitId!;
      const sel = new Set(doc.selected_unit_ids);
      pushStep2UndoSnapshot(doc.id, doc.selected_unit_ids);

      if (ev.shiftKey && state.step2LastClickedUnit) {
        const all = listOrderedUnits(doc);
        const i1 = all.indexOf(state.step2LastClickedUnit);
        const i2 = all.indexOf(uid);
        if (i1 >= 0 && i2 >= 0) {
          const [lo, hi] = i1 <= i2 ? [i1, i2] : [i2, i1];
          for (let i = lo; i <= hi; i++) sel.add(all[i]);
          doc.selected_unit_ids = Array.from(sel);
          syncStep2CanvasSelectionInPlace(uid);
          void persistStep2Selections();
          return;
        }
      }

      const willSelect = !sel.has(uid);
      if (willSelect) sel.add(uid);
      else sel.delete(uid);
      doc.selected_unit_ids = Array.from(sel);
      state.step2LastClickedUnit = uid;
      state.isDraggingStep2 = true;
      state.dragSelectMode = willSelect;
      syncStep2CanvasSelectionInPlace(uid);
    });

    el.addEventListener('mouseenter', () => {
      if (!state.isDraggingStep2) return;
      const doc = getActiveDoc();
      if (!doc) return;
      const uid = el.dataset.unitId!;
      const sel = new Set(doc.selected_unit_ids);
      const changed = state.dragSelectMode ? !sel.has(uid) : sel.has(uid);
      if (!changed) return;
      if (state.dragSelectMode) sel.add(uid);
      else sel.delete(uid);
      doc.selected_unit_ids = Array.from(sel);
      syncStep2CanvasSelectionInPlace(uid);
    });
  });

  // ---------- Bước 3 (FLIP Reorder + Drag & Drop + Live Filename) ----------
  const reorderFragWithFlip = async (fromIdx: number, toIdx: number) => {
    if (fromIdx === toIdx || toIdx < 0 || toIdx >= state.fragments.length) return;
    const movedId = state.fragments[fromIdx]?.id ?? null;
    const listEl = document.getElementById('step3-frag-list');
    const before = captureFlipRects(listEl, '.fragment-card', 'data-frag-key');

    state.fragments = await api.reorderFragment(fromIdx, toIdx);
    state.flashFragmentId = movedId;
    suppressStaggerOnce = true;
    renderStage('none');
    suppressStaggerOnce = false;
    playFlipRects(
      document.getElementById('step3-frag-list'),
      '.fragment-card',
      'data-frag-key',
      before,
      movedId,
    );

    window.setTimeout(() => {
      state.flashFragmentId = null;
      document
        .querySelectorAll('.fragment-card.flash')
        .forEach((c) => c.classList.remove('flash'));
    }, 680);
  };

  stage.querySelectorAll<HTMLButtonElement>('[data-frag-up]').forEach((btn) => {
    btn.addEventListener('click', () => {
      const idx = Number(btn.dataset.fragUp);
      void reorderFragWithFlip(idx, idx - 1);
    });
  });

  stage.querySelectorAll<HTMLButtonElement>('[data-frag-down]').forEach((btn) => {
    btn.addEventListener('click', () => {
      const idx = Number(btn.dataset.fragDown);
      void reorderFragWithFlip(idx, idx + 1);
    });
  });

  stage.querySelectorAll<HTMLElement>('.fragment-card[data-frag-idx]').forEach((card) => {
    const grip = card.querySelector<HTMLElement>('.drag-grip');
    grip?.addEventListener('mousedown', () => {
      card.draggable = true;
    });
    grip?.addEventListener('mouseup', () => {
      card.draggable = false;
    });
    card.addEventListener('dragstart', (ev) => {
      const idx = Number(card.dataset.fragIdx);
      state.draggedFragIdx = idx;
      card.classList.add('dragging');
      if (ev.dataTransfer) {
        ev.dataTransfer.effectAllowed = 'move';
      }
    });
    card.addEventListener('dragend', () => {
      card.draggable = false;
      state.draggedFragIdx = null;
      card.classList.remove('dragging');
      stage
        .querySelectorAll('.fragment-card.drag-target-over')
        .forEach((c) => c.classList.remove('drag-target-over'));
    });
    card.addEventListener('dragover', (ev) => {
      if (state.draggedFragIdx === null) return;
      ev.preventDefault();
      const targetIdx = Number(card.dataset.fragIdx);
      if (targetIdx !== state.draggedFragIdx) {
        card.classList.add('drag-target-over');
      }
    });
    card.addEventListener('dragleave', () => {
      card.classList.remove('drag-target-over');
    });
    card.addEventListener('drop', (ev) => {
      ev.preventDefault();
      card.classList.remove('drag-target-over');
      const from = state.draggedFragIdx;
      const to = Number(card.dataset.fragIdx);
      state.draggedFragIdx = null;
      if (from !== null && !Number.isNaN(to) && from !== to) {
        void reorderFragWithFlip(from, to);
      }
    });
  });

  stage.querySelectorAll<HTMLButtonElement>('[data-frag-del]').forEach((btn) => {
    btn.addEventListener('click', async () => {
      const fid = btn.dataset.fragDel!;
      const idx = state.fragments.findIndex((f) => f.id === fid);
      const cardEl = btn.closest<HTMLElement>('.fragment-card');
      await animateExit(cardEl, 'is-removing', 195);

      const listEl = document.getElementById('step3-frag-list');
      const before = captureFlipRects(listEl, '.fragment-card', 'data-frag-key');
      state.fragments = await api.deleteFragment(fid);
      suppressStaggerOnce = true;
      renderStage('none');
      suppressStaggerOnce = false;
      renderTopbar();
      renderFooter();
      playFlipRects(document.getElementById('step3-frag-list'), '.fragment-card', 'data-frag-key', before);

      showSnackbar(`Đã bỏ phần số ${idx + 1}.`, async () => {
        const beforeUndo = captureFlipRects(
          document.getElementById('step3-frag-list'),
          '.fragment-card',
          'data-frag-key',
        );
        state.fragments = await api.undoDeleteFragment();
        suppressStaggerOnce = true;
        renderStage('none');
        suppressStaggerOnce = false;
        renderTopbar();
        renderFooter();
        playFlipRects(
          document.getElementById('step3-frag-list'),
          '.fragment-card',
          'data-frag-key',
          beforeUndo,
        );
      });
    });
  });

  stage.querySelectorAll<HTMLButtonElement>('[data-frag-expand]').forEach((btn) => {
    btn.addEventListener('click', () => {
      const fid = btn.dataset.fragExpand!;
      const f = state.fragments.find((x) => x.id === fid);
      const isNowExpanded = !state.expandedFragments.has(fid);
      if (isNowExpanded) state.expandedFragments.add(fid);
      else state.expandedFragments.delete(fid);

      const card = btn.closest<HTMLElement>('.fragment-card');
      const box = card?.querySelector<HTMLElement>('.fragment-preview-box');
      if (f && box) {
        box.textContent = isNowExpanded ? f.full_text : f.preview_text;
        box.classList.toggle('expanded', isNowExpanded);
        btn.innerHTML = isNowExpanded
          ? `${icons.chevronUp(15)} <span>Thu gọn</span>`
          : `${icons.chevronDown(15)} <span>Xem đầy đủ</span>`;
        return;
      }
      suppressStaggerOnce = true;
      renderStage('none');
      suppressStaggerOnce = false;
    });
  });

  stage.querySelectorAll<HTMLInputElement>('[data-toggle-header]').forEach((cb) => {
    cb.addEventListener('change', async () => {
      const fid = cb.dataset.toggleHeader!;
      const f = state.fragments.find((x) => x.id === fid);
      if (!f) return;
      state.fragments = await api.setFragmentOptions(fid, cb.checked, f.join_with_previous_table);
      suppressStaggerOnce = true;
      renderStage('none');
      suppressStaggerOnce = false;
    });
  });

  stage.querySelectorAll<HTMLInputElement>('[data-toggle-join]').forEach((cb) => {
    cb.addEventListener('change', async () => {
      const fid = cb.dataset.toggleJoin!;
      const f = state.fragments.find((x) => x.id === fid);
      if (!f) return;
      state.fragments = await api.setFragmentOptions(fid, f.include_table_header, cb.checked);
      suppressStaggerOnce = true;
      renderStage('none');
      suppressStaggerOnce = false;
    });
  });

  const nameInput = stage.querySelector<HTMLInputElement>('#output-name-input');
  const syncOutputNameLive = async (name: string) => {
    const dir = state.outputSpec?.output_dir ?? '';
    state.outputSpec = await api.updateOutputSpec(name, dir);
    const wrap = document.getElementById('output-name-wrap');
    const feedback = document.getElementById('output-spec-feedback');
    if (wrap) wrap.classList.toggle('has-error', Boolean(state.outputSpec.name_error));
    if (feedback) feedback.innerHTML = renderOutputSpecFeedbackHtml(state.outputSpec);
    renderTopbar();
    renderFooter();
  };

  nameInput?.addEventListener('input', () => {
    if (outputSpecDebounce !== null) window.clearTimeout(outputSpecDebounce);
    const val = nameInput.value;
    outputSpecDebounce = window.setTimeout(() => {
      void syncOutputNameLive(val);
    }, 220);
  });
  nameInput?.addEventListener('change', () => {
    if (outputSpecDebounce !== null) window.clearTimeout(outputSpecDebounce);
    void syncOutputNameLive(nameInput.value);
  });

  stage.querySelector('#btn-pick-output-dir')?.addEventListener('click', async () => {
    const chosen = await pickDirectory(state.outputSpec?.output_dir);
    if (!chosen) return;
    state.outputSpec = await api.updateOutputSpec(state.outputSpec?.output_name ?? '', chosen);
    suppressStaggerOnce = true;
    renderStage('none');
    suppressStaggerOnce = false;
    renderTopbar();
    renderFooter();
  });

  // ---------- Bước 4 ----------
  stage.querySelector('#btn-s4-undo')?.addEventListener('click', () => void doUndoEdit());
  stage.querySelector('#btn-s4-redo')?.addEventListener('click', () => void doRedoEdit());

  const applyStep4Zoom = (nextZoom: number) => {
    state.step4Zoom = Math.max(75, Math.min(200, nextZoom));
    const page = document.getElementById('step4-a4-page');
    const readout = document.getElementById('btn-s4-zoom-reset');
    if (page) page.style.fontSize = `${Math.round((14 * state.step4Zoom) / 100)}pt`;
    if (readout) readout.textContent = `${state.step4Zoom}%`;
  };
  stage.querySelector('#btn-s4-zoom-out')?.addEventListener('click', () => applyStep4Zoom(state.step4Zoom - 15));
  stage.querySelector('#btn-s4-zoom-in')?.addEventListener('click', () => applyStep4Zoom(state.step4Zoom + 15));
  stage.querySelector('#btn-s4-zoom-reset')?.addEventListener('click', () => applyStep4Zoom(100));

  stage.querySelector<HTMLInputElement>('#chk-show-origins')?.addEventListener('change', (ev) => {
    state.showOrigins = (ev.target as HTMLInputElement).checked;
    renderStage('none');
  });

  stage.querySelectorAll<HTMLButtonElement>('[data-scroll-frag]').forEach((btn) => {
    btn.addEventListener('click', () => {
      document
        .getElementById(`frag-${btn.dataset.scrollFrag}`)
        ?.scrollIntoView({ behavior: 'smooth', block: 'start' });
    });
  });

  stage.querySelectorAll<HTMLButtonElement>('[data-scroll-warn]').forEach((btn) => {
    btn.addEventListener('click', () => {
      const bid = btn.dataset.scrollWarn!;
      const target = stage.querySelector<HTMLElement>(
        `[data-preview-block-id="${CSS.escape(bid)}"]`,
      );
      if (target) {
        target.scrollIntoView({ behavior: 'smooth', block: 'center' });
        triggerMicroPop(target, 'just-toggled');
      }
    });
  });

  stage.querySelectorAll<HTMLElement>('[data-preview-block-id]').forEach((el) => {
    el.addEventListener('click', (ev) => {
      const bid = el.dataset.previewBlockId!;
      const fid = el.dataset.fragmentId!;
      if (state.aiSelectedFragId && state.aiSelectedFragId !== fid) {
        state.aiSelectedBlocks.clear();
        state.aiSelectedFragId = fid;
        state.aiSelectedBlocks.add(bid);
        state.aiLastClickedBlock = bid;
        syncStep4A4SelectionInPlace();
        syncStep4AiPanelInPlace();
        showSnackbar('Mỗi lần chỉ sửa được trong một phần. Máy đã chuyển sang phần mới bấm.');
        return;
      }
      state.aiSelectedFragId = fid;
      if (ev.shiftKey && state.aiLastClickedBlock && state.preview) {
        const range = state.preview.fragment_ranges.find((r) => r.fragment_id === fid);
        if (range) {
          const i1 = range.block_ids.indexOf(state.aiLastClickedBlock);
          const i2 = range.block_ids.indexOf(bid);
          if (i1 >= 0 && i2 >= 0) {
            const [lo, hi] = i1 <= i2 ? [i1, i2] : [i2, i1];
            if (hi - lo + 1 > 30) {
              showSnackbar(
                `Vùng chọn hơi lớn. ${pronounCap()} hãy chọn nhỏ lại (tối đa 30 khối) nhé.`,
              );
              return;
            }
            for (let i = lo; i <= hi; i++) state.aiSelectedBlocks.add(range.block_ids[i]);
            syncStep4A4SelectionInPlace();
            syncStep4AiPanelInPlace();
            return;
          }
        }
      }
      if (state.aiSelectedBlocks.has(bid)) {
        state.aiSelectedBlocks.delete(bid);
        if (state.aiSelectedBlocks.size === 0) state.aiSelectedFragId = null;
      } else {
        if (state.aiSelectedBlocks.size >= 30) {
          showSnackbar(
            `Vùng chọn hơi lớn. ${pronounCap()} hãy chọn nhỏ lại, chỉ đúng chỗ bị lỗi nhé.`,
          );
          return;
        }
        state.aiSelectedBlocks.add(bid);
      }
      state.aiLastClickedBlock = bid;
      syncStep4A4SelectionInPlace();
      syncStep4AiPanelInPlace();
    });
  });

  const aiPanel = stage.querySelector<HTMLElement>('#step4-ai-panel');
  if (aiPanel) {
    bindStep4AiPanelEvents(aiPanel);
  }

  stage.querySelector('#btn-fix-undo')?.addEventListener('click', () => void doUndoEdit());
  stage.querySelector('#btn-fix-diff')?.addEventListener('click', () => {
    state.showDiffModal = true;
    renderOverlays();
  });
  stage.querySelector('#btn-fix-keep')?.addEventListener('click', () => {
    state.lastFixResult = null;
    state.recentlyFixedIds.clear();
    renderStage('none');
  });

  // ---------- Màn hình xuất thành công ----------
  stage.querySelector('#btn-open-word')?.addEventListener('click', async () => {
    if (!state.exportSuccess) return;
    try {
      await openWordFile(state.exportSuccess.saved_path);
    } catch {
      await revealInExplorer(state.exportSuccess.saved_path);
      showSnackbar('Máy chưa có Word để mở file. File đã được lưu ở thư mục này.');
    }
  });
  stage.querySelector('#btn-open-folder')?.addEventListener('click', async () => {
    if (!state.exportSuccess) return;
    await revealInExplorer(state.exportSuccess.saved_path);
  });
  stage.querySelector('#btn-back-to-edit')?.addEventListener('click', () => {
    state.exportSuccess = null;
    renderAll('backward', true);
  });
  stage.querySelector('#btn-success-new')?.addEventListener('click', startFreshSessionWithConfirm);
  stage.querySelector<HTMLInputElement>('#chk-auto-open')?.addEventListener('change', async (ev) => {
    if (!state.settings) return;
    state.settings.config.auto_open_after_export = (ev.target as HTMLInputElement).checked;
    state.settings = await api.saveSettings(state.settings.config);
  });
}

function bindStep4AiPanelEvents(panel: HTMLElement): void {
  panel.querySelector('#btn-clear-ai-sel')?.addEventListener('click', () => {
    state.aiSelectedBlocks.clear();
    state.aiSelectedFragId = null;
    syncStep4A4SelectionInPlace();
    syncStep4AiPanelInPlace();
  });
  panel.querySelectorAll<HTMLButtonElement>('[data-issue-key]').forEach((btn) => {
    btn.addEventListener('click', () => {
      const k = btn.dataset.issueKey!;
      if (state.aiSelectedIssues.has(k)) state.aiSelectedIssues.delete(k);
      else state.aiSelectedIssues.add(k);
      syncStep4AiPanelInPlace();
    });
  });
  panel.querySelector<HTMLInputElement>('#ai-note-input')?.addEventListener('input', (ev) => {
    state.aiNote = (ev.target as HTMLInputElement).value;
  });
  panel.querySelector('#btn-local-fix')?.addEventListener('click', () => void applyLocalFixNow());
  panel.querySelector('#btn-ai-fix')?.addEventListener('click', () => void requestAiFixNow());
  panel.querySelector('#btn-revert-frag')?.addEventListener('click', async () => {
    if (!state.aiSelectedFragId) return;
    state.preview = await api.revertFragment(state.aiSelectedFragId);
    state.aiSelectedBlocks.clear();
    state.aiSelectedFragId = null;
    renderStage('none');
    showSnackbar('Đã khôi phục phần này về như lúc mới ghép.');
  });
}

function bindModalEvents(modalsRoot: HTMLElement): void {
  modalsRoot.querySelector('#btn-rec-resume')?.addEventListener('click', async () => {
    const rec = state.recoverable;
    if (!rec) return;
    state.recoverable = null;
    renderOverlays();
    const savedStep = await withLoading('Đang khôi phục bài làm dở…', () =>
      api.resumeSession(rec.session_id),
    );
    const targetStep = (savedStep && savedStep >= 1 && savedStep <= 4 ? savedStep : 1) as StepNum;
    await refreshStepData(targetStep);
    renderAll('fade', true);
  });

  modalsRoot.querySelector('#btn-rec-new')?.addEventListener('click', async () => {
    state.recoverable = null;
    renderOverlays();
    await api.startNewSession(true);
    await refreshStepData(1);
    renderAll('fade', true);
  });

  modalsRoot.querySelector('#btn-close-doc-guide')?.addEventListener('click', () => {
    closeModalAnimated(() => {
      state.docGuideFileName = null;
    });
  });

  modalsRoot.querySelector('#btn-confirm-cancel')?.addEventListener('click', () => {
    closeModalAnimated(() => {
      state.confirmModal = null;
    });
  });

  modalsRoot.querySelector('#btn-confirm-ok')?.addEventListener('click', () => {
    const fn = state.confirmModal?.onConfirm;
    if (fn) void fn();
  });

  modalsRoot.querySelector('#btn-close-help')?.addEventListener('click', () => {
    closeModalAnimated(() => {
      state.showHelp = false;
    });
  });

  modalsRoot.querySelector('#btn-diff-close')?.addEventListener('click', () => {
    closeModalAnimated(() => {
      state.showDiffModal = false;
    });
  });

  modalsRoot.querySelector('#btn-diff-undo')?.addEventListener('click', async () => {
    state.showDiffModal = false;
    renderOverlays();
    await doUndoEdit();
  });

  // Cài đặt
  modalsRoot.querySelector('#btn-close-settings')?.addEventListener('click', () => {
    closeModalAnimated(() => {
      state.showSettings = false;
    });
  });

  modalsRoot.querySelector('#btn-toggle-advanced')?.addEventListener('click', () => {
    state.settingsAdvancedOpen = !state.settingsAdvancedOpen;
    renderOverlays();
  });

  modalsRoot.querySelector('#btn-reset-profile')?.addEventListener('click', async () => {
    state.settings = await api.resetDefaultProfile();
    renderOverlays();
    showSnackbar('Đã khôi phục hồ sơ định dạng mặc định.');
  });

  modalsRoot.querySelector('#btn-save-settings')?.addEventListener('click', async () => {
    if (!state.settings) return;
    const cfg: AppConfig = structuredClone(state.settings.config);
    const val = (id: string) =>
      (modalsRoot.querySelector(id) as HTMLInputElement | HTMLSelectElement | null)?.value;
    cfg.ui_font_scale = Number(val('#set-font-scale') || cfg.ui_font_scale);
    cfg.pronoun = val('#set-pronoun') || cfg.pronoun;
    cfg.profile.author = val('#set-author') ?? cfg.profile.author;
    cfg.profile.body_font = val('#set-body-font') || cfg.profile.body_font;
    cfg.profile.body_font_size_pt = Number(val('#set-body-pt') || cfg.profile.body_font_size_pt);
    cfg.profile.table_font_size_pt = Number(val('#set-table-pt') || cfg.profile.table_font_size_pt);
    cfg.profile.margin_left_cm = Number(val('#set-m-left') || cfg.profile.margin_left_cm);
    cfg.profile.margin_right_cm = Number(val('#set-m-right') || cfg.profile.margin_right_cm);
    cfg.profile.margin_top_cm = Number(val('#set-m-top') || cfg.profile.margin_top_cm);
    cfg.profile.margin_bottom_cm = Number(val('#set-m-bottom') || cfg.profile.margin_bottom_cm);
    const stripCb = modalsRoot.querySelector('#set-strip-pb') as HTMLInputElement | null;
    if (stripCb) cfg.profile.strip_page_breaks = stripCb.checked;

    if (state.settingsAdvancedOpen) {
      cfg.ai_provider = val('#set-ai-provider') || cfg.ai_provider;
      cfg.ai_model = val('#set-ai-model') || cfg.ai_model;
      cfg.ai_endpoint = val('#set-ai-endpoint') ?? cfg.ai_endpoint;
      cfg.ai_daily_limit = Number(val('#set-ai-limit') || cfg.ai_daily_limit);
    }

    try {
      state.settings = await api.saveSettings(cfg);
      applyFontScale(state.settings.config.ui_font_scale);
      state.showSettings = false;
      if (state.step === 4 && !state.exportSuccess) {
        state.preview = await api.composePreview();
      }
      renderAll('none');
      showSnackbar('Đã lưu cài đặt.');
    } catch (err) {
      handleUiError(err);
    }
  });

  modalsRoot.querySelector('#set-api-key')?.addEventListener('input', (ev) => {
    state.settingsApiKeyDraft = (ev.target as HTMLInputElement).value;
  });

  modalsRoot.querySelector('#btn-save-apikey')?.addEventListener('click', async () => {
    try {
      state.settings = await api.setApiKey(state.settingsApiKeyDraft);
      state.settingsApiKeyDraft = '';
      state.settingsTestMsg = 'Đã lưu khóa an toàn trong Windows Credential Manager.';
      renderOverlays();
    } catch (err) {
      handleUiError(err);
    }
  });

  modalsRoot.querySelector('#btn-test-ai')?.addEventListener('click', async () => {
    state.settingsTestMsg = 'Đang kiểm tra kết nối…';
    renderOverlays();
    try {
      state.settingsTestMsg = await api.testAiConnection();
    } catch (err) {
      state.settingsTestMsg = (err as UiError)?.message_vi || 'Không kết nối được.';
    }
    renderOverlays();
  });

  modalsRoot.querySelector('#btn-debug-bundle')?.addEventListener('click', async () => {
    try {
      const path = await api.exportDebugBundle();
      showSnackbar(`Đã xuất gói báo lỗi tại: ${path}`);
    } catch (err) {
      handleUiError(err);
    }
  });
}

void initApp();
