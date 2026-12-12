import { invoke, convertFileSrc, isTauri } from '@tauri-apps/api/core';
import { getCurrentWebview } from '@tauri-apps/api/webview';
import { open } from '@tauri-apps/plugin-dialog';
import { openPath, revealItemInDir } from '@tauri-apps/plugin-opener';
import { getBrowserDemoPaths, invokeBrowserMock } from './browserPreviewMock';
import type {
  AddFilesResult,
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

function parseUiError(err: unknown): UiError {
  if (typeof err === 'object' && err !== null && 'message_vi' in err) {
    const e = err as { code?: string; message_vi: string };
    return { code: e.code ?? 'UNKNOWN', message_vi: e.message_vi };
  }
  if (typeof err === 'string') {
    try {
      const parsed = JSON.parse(err) as { code?: string; message_vi?: string };
      if (parsed.message_vi) {
        return { code: parsed.code ?? 'UNKNOWN', message_vi: parsed.message_vi };
      }
    } catch {
      // ignore
    }
    return { code: 'UNKNOWN', message_vi: err };
  }
  return {
    code: 'UNKNOWN',
    message_vi: 'Có trục trặc nhỏ. Bài của cô vẫn được giữ an toàn. Cô thử lại nhé.',
  };
}

async function callCmd<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  if (!isTauri()) {
    return invokeBrowserMock<T>(cmd, args);
  }
  try {
    return await invoke<T>(cmd, args);
  } catch (err) {
    throw parseUiError(err);
  }
}

export function assetSrc(bytesPath: string): string {
  try {
    return convertFileSrc(bytesPath);
  } catch {
    return '';
  }
}

export async function pickDocxFiles(defaultDir?: string): Promise<string[]> {
  if (!isTauri()) {
    return getBrowserDemoPaths();
  }
  const res = await open({
    multiple: true,
    defaultPath: defaultDir || undefined,
    filters: [
      {
        name: 'Giáo án Word (*.docx)',
        extensions: ['docx', 'docm', 'dotx', 'doc'],
      },
    ],
  });
  if (!res) return [];
  return Array.isArray(res) ? res : [res];
}

export async function pickDirectory(defaultDir?: string): Promise<string | null> {
  if (!isTauri()) {
    return defaultDir || 'D:\\GiaoAn\\BaiGhepMoi';
  }
  const res = await open({
    directory: true,
    multiple: false,
    defaultPath: defaultDir || undefined,
  });
  if (!res || Array.isArray(res)) return null;
  return res;
}

export async function openWordFile(path: string): Promise<void> {
  if (!isTauri()) return;
  await openPath(path);
}

export async function revealInExplorer(path: string): Promise<void> {
  if (!isTauri()) return;
  await revealItemInDir(path);
}

/** Lắng nghe sự kiện kéo thả file native từ File Explorer trên Tauri v2 (FR-1-02). */
export async function listenNativeFileDrop(
  onHover: (active: boolean) => void,
  onDrop: (paths: string[]) => void,
): Promise<void> {
  try {
    await getCurrentWebview().onDragDropEvent((event) => {
      const p = event.payload;
      if (p.type === 'enter' || p.type === 'over') {
        onHover(true);
      } else if (p.type === 'leave') {
        onHover(false);
      } else if (p.type === 'drop') {
        onHover(false);
        if (p.paths.length > 0) {
          onDrop(p.paths);
        }
      }
    });
  } catch {
    // Bỏ qua khi chạy ngoài môi trường Tauri WebView
  }
}

export const api = {
  checkRecoverableSession: () =>
    callCmd<RecoverableSessionSummary | null>('check_recoverable_session'),
  resumeSession: (sessionId: string) => callCmd<number>('resume_session', { sessionId }),
  startNewSession: (archivePrevious: boolean) =>
    callCmd<void>('start_new_session', { archivePrevious }),
  setCurrentStep: (step: number) => callCmd<void>('set_current_step', { step }),

  // Bước 1
  listSources: () => callCmd<SourceSummary[]>('list_sources'),
  addSourceFiles: (paths: string[]) => callCmd<AddFilesResult>('add_source_files', { paths }),
  removeSourceFile: (sourceId: string) =>
    callCmd<SourceSummary[]>('remove_source_file', { sourceId }),
  reorderSourceFile: (from: number, to: number) =>
    callCmd<SourceSummary[]>('reorder_source_file', { from, to }),

  // Bước 2
  getSourceDocument: (sourceId: string) =>
    callCmd<SourceDocumentView>('get_source_document', { sourceId }),
  setFileSelections: (sourceId: string, unitIds: string[]) =>
    callCmd<FragmentView[]>('set_file_selections', { sourceId, unitIds }),

  // Bước 3
  listFragments: () => callCmd<FragmentView[]>('list_fragments'),
  reorderFragment: (from: number, to: number) =>
    callCmd<FragmentView[]>('reorder_fragment', { from, to }),
  deleteFragment: (fragmentId: string) =>
    callCmd<FragmentView[]>('delete_fragment', { fragmentId }),
  undoDeleteFragment: () => callCmd<FragmentView[]>('undo_delete_fragment'),
  setFragmentOptions: (
    fragmentId: string,
    includeTableHeader: boolean,
    joinWithPreviousTable: boolean,
  ) =>
    callCmd<FragmentView[]>('set_fragment_options', {
      fragmentId,
      includeTableHeader,
      joinWithPreviousTable,
    }),
  getOutputSpec: () => callCmd<OutputSpecView>('get_output_spec'),
  updateOutputSpec: (name: string, dir: string) =>
    callCmd<OutputSpecView>('update_output_spec', { name, dir }),

  // Bước 4
  composePreview: () => callCmd<PreviewResponse>('compose_preview'),
  checkAiAvailability: () => callCmd<AiAvailability>('check_ai_availability'),
  applyLocalFix: (fragmentId: string, blockIds: string[], issueTypes: string[]) =>
    callCmd<FixResult>('apply_local_fix', { fragmentId, blockIds, issueTypes }),
  requestAiFix: (
    fragmentId: string,
    blockIds: string[],
    issueTypes: string[],
    userNote: string,
  ) =>
    callCmd<FixResult>('request_ai_fix', {
      fragmentId,
      blockIds,
      issueTypes,
      userNote,
    }),
  cancelAiFix: () => callCmd<void>('cancel_ai_fix'),
  revertFragment: (fragmentId: string) =>
    callCmd<PreviewResponse>('revert_fragment', { fragmentId }),
  undoEdit: () => callCmd<PreviewResponse>('undo_edit'),
  redoEdit: () => callCmd<PreviewResponse>('redo_edit'),
  exportDocx: () => callCmd<ExportResult>('export_docx'),

  // Cài đặt
  getSettings: () => callCmd<SettingsView>('get_settings'),
  saveSettings: (config: AppConfig) => callCmd<SettingsView>('save_settings', { config }),
  resetDefaultProfile: () => callCmd<SettingsView>('reset_default_profile'),
  setApiKey: (apiKey: string) => callCmd<SettingsView>('set_api_key', { apiKey }),
  testAiConnection: () => callCmd<string>('test_ai_connection'),
  exportDebugBundle: () => callCmd<string>('export_debug_bundle'),
};
