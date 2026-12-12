import type {
  AddFilesResult,
  AiAvailability,
  AppConfig,
  Block,
  ExportResult,
  FixResult,
  FragmentView,
  IrDocument,
  OutputSpecView,
  PreviewResponse,
  QualityWarning,
  SettingsView,
  SourceDocumentView,
  SourceSummary,
} from './types';

/**
 * Mô phỏng dữ liệu giáo án chân thực chỉ dùng khi mở giao diện trên trình duyệt web (ngoài Tauri WebView),
 * giúp xem trước & trải nghiệm mượt mà toàn bộ luồng 4 bước qua `npm run dev`.
 */

const delay = (ms: number) => new Promise((r) => window.setTimeout(r, ms));

function makePara(
  id: string,
  text: string,
  role: 'normal' | 'title' | 'heading1' | 'heading2' | 'heading3' = 'normal',
  bold = false,
): Block {
  return {
    type: 'paragraph',
    id,
    role,
    align: role === 'title' ? 'center' : 'left',
    inlines: [{ type: 'text', text, marks: bold ? { bold: true } : undefined }],
  };
}

const SAMPLE_DOCS: Record<
  string,
  { summary: SourceSummary; ir: IrDocument; sections: Record<string, string[]> }
> = {
  'src-1': {
    summary: {
      id: 'src-1',
      file_name: 'Unit_5_Inventions_Getting_Started.docx',
      original_path: 'D:\\GiaoAn\\TiengAnh10\\Unit_5_Inventions_Getting_Started.docx',
      estimated_pages: 4,
      selected_fragment_count: 0,
      warnings: [],
    },
    sections: {
      'b-102': ['b-102', 'b-103', 'b-104'],
      'b-105': ['b-105', 'tbl-1:G0', 'tbl-1:G1', 'tbl-1:G2'],
    },
    ir: {
      schema_version: '1.0',
      assets: {},
      lists: {},
      equations: {},
      blocks: [
        makePara('b-101', 'UNIT 5: INVENTIONS — LESSON 1: GETTING STARTED', 'title', true),
        makePara('b-102', 'I. OBJECTIVES (Mục tiêu bài học)', 'heading1', true),
        {
          type: 'paragraph',
          id: 'b-103',
          role: 'normal',
          align: 'left',
          inlines: [
            { type: 'text', text: '1. Knowledge: By the end of this lesson,' },
            { type: 'line_break' },
            { type: 'text', text: 'students will gain an overview about Inventions for education' },
            { type: 'line_break' },
            { type: 'text', text: 'and identify key vocabulary related to computers and AI.' },
          ],
        },
        makePara(
          'b-104',
          '2. Competences: Develop communication skills, collaborative teamwork, and active listening in pair work.',
        ),
        makePara('b-105', 'II. TEACHING PROCEDURES (Tiến trình dạy học)', 'heading1', true),
        {
          type: 'table',
          id: 'tbl-1',
          grid_cols: [2200, 4200, 3600],
          header_rows: 1,
          rows: [
            {
              id: 'r-1',
              cant_split: true,
              cells: [
                {
                  id: 'c-11',
                  grid_span: 1,
                  v_merge: 'none',
                  v_align: 'center',
                  blocks: [makePara('cp-11', 'Stage / Time', 'normal', true)],
                },
                {
                  id: 'c-12',
                  grid_span: 1,
                  v_merge: 'none',
                  v_align: 'center',
                  blocks: [makePara('cp-12', "Teacher's & Students' Activities", 'normal', true)],
                },
                {
                  id: 'c-13',
                  grid_span: 1,
                  v_merge: 'none',
                  v_align: 'center',
                  blocks: [makePara('cp-13', 'Expected Outcomes', 'normal', true)],
                },
              ],
            },
            {
              id: 'r-2',
              cant_split: false,
              cells: [
                {
                  id: 'c-21',
                  grid_span: 1,
                  v_merge: 'none',
                  v_align: 'top',
                  blocks: [makePara('cp-21', 'Warm-up (5 mins)', 'normal', true)],
                },
                {
                  id: 'c-22',
                  grid_span: 1,
                  v_merge: 'none',
                  v_align: 'top',
                  blocks: [
                    makePara(
                      'cp-22',
                      'Game: Guessing the Invention. Teacher shows 4 visual clues about laptop, smartphone, and artificial intelligence.',
                    ),
                  ],
                },
                {
                  id: 'c-23',
                  grid_span: 1,
                  v_merge: 'none',
                  v_align: 'top',
                  blocks: [makePara('cp-23', 'Students raise hands and guess key terms accurately.')],
                },
              ],
            },
            {
              id: 'r-3',
              cant_split: false,
              cells: [
                {
                  id: 'c-31',
                  grid_span: 1,
                  v_merge: 'none',
                  v_align: 'top',
                  blocks: [makePara('cp-31', 'Task 1: Listen & Read (12 mins)', 'normal', true)],
                },
                {
                  id: 'c-32',
                  grid_span: 1,
                  v_merge: 'none',
                  v_align: 'top',
                  blocks: [
                    makePara(
                      'cp-32',
                      'Teacher plays the recording twice and asks students to underline hardware components and educational apps.',
                    ),
                  ],
                },
                {
                  id: 'c-33',
                  grid_span: 1,
                  v_merge: 'none',
                  v_align: 'top',
                  blocks: [makePara('cp-33', 'Key vocabulary: hardware, processor, RAM, AI assistant.')],
                },
              ],
            },
          ],
        },
      ],
    },
  },
  'src-2': {
    summary: {
      id: 'src-2',
      file_name: 'Giao_an_bo_sung_Bai_tap_cung_co.docx',
      original_path: 'D:\\GiaoAn\\TiengAnh10\\Giao_an_bo_sung_Bai_tap_cung_co.docx',
      estimated_pages: 3,
      selected_fragment_count: 0,
      warnings: [],
    },
    sections: {
      'b-201': ['b-201', 'b-202', 'b-203'],
    },
    ir: {
      schema_version: '1.0',
      assets: {},
      lists: {},
      equations: {},
      blocks: [
        {
          type: 'table',
          id: 'tbl-2',
          grid_cols: [2200, 4200, 3600],
          header_rows: 1,
          rows: [
            {
              id: 'r2-1',
              cant_split: true,
              cells: [
                {
                  id: 'c2-11',
                  grid_span: 1,
                  v_merge: 'none',
                  v_align: 'center',
                  blocks: [makePara('cp2-11', 'Stage / Time', 'normal', true)],
                },
                {
                  id: 'c2-12',
                  grid_span: 1,
                  v_merge: 'none',
                  v_align: 'center',
                  blocks: [makePara('cp2-12', "Teacher's & Students' Activities", 'normal', true)],
                },
                {
                  id: 'c2-13',
                  grid_span: 1,
                  v_merge: 'none',
                  v_align: 'center',
                  blocks: [makePara('cp2-13', 'Expected Outcomes', 'normal', true)],
                },
              ],
            },
            {
              id: 'r2-2',
              cant_split: false,
              cells: [
                {
                  id: 'c2-21',
                  grid_span: 1,
                  v_merge: 'none',
                  v_align: 'top',
                  blocks: [makePara('cp2-21', 'Task 2: Group Discussion (10 mins)', 'normal', true)],
                },
                {
                  id: 'c2-22',
                  grid_span: 1,
                  v_merge: 'none',
                  v_align: 'top',
                  blocks: [
                    makePara(
                      'cp2-22',
                      'Students work in groups of 4 to vote for the most useful invention in their classroom and present 2 reasons.',
                    ),
                  ],
                },
                {
                  id: 'c2-23',
                  grid_span: 1,
                  v_merge: 'none',
                  v_align: 'top',
                  blocks: [makePara('cp2-23', 'Short 1-minute oral presentation per group.')],
                },
              ],
            },
          ],
        },
        makePara('b-201', 'III. WRAP-UP & HOMEWORK (Củng cố & Dặn dò)', 'heading1', true),
        makePara(
          'b-202',
          '- Giáo viên tóm tắt các từ vựng trọng tâm về phát minh công nghệ trong giáo dục hiện đại.',
        ),
        makePara(
          'b-203',
          '- Bài tập về nhà: Viết đoạn văn ngắn (100–120 từ) giới thiệu một thiết bị hỗ trợ học tập hữu ích nhất.',
        ),
      ],
    },
  },
};

let mockConfig: AppConfig = {
  ui_font_scale: 100,
  pronoun: 'cô',
  default_output_dir: 'D:\\GiaoAn\\BaiGhepMoi',
  last_open_dir: 'D:\\GiaoAn\\TiengAnh10',
  auto_open_after_export: true,
  profile: {
    page_width_cm: 21,
    page_height_cm: 29.7,
    margin_top_cm: 2,
    margin_bottom_cm: 2,
    margin_left_cm: 3,
    margin_right_cm: 2,
    body_font: 'Times New Roman',
    body_font_size_pt: 14,
    table_font_size_pt: 13,
    line_spacing: 1.3,
    space_after_pt: 6,
    table_space_after_pt: 3,
    ipa_fallback_font: 'Segoe UI',
    max_image_height_cm: 12,
    strip_page_breaks: true,
    author: 'Cô Nguyễn Thị Lan',
  },
  ai_provider: 'gemini',
  ai_endpoint: '',
  ai_model: 'gemini-2.5-flash',
  ai_timeout_secs: 30,
  ai_daily_limit: 30,
  ai_used_today: 2,
  ai_usage_date: '2026-12-12',
  ai_consent_given: true,
};

let mockHasKey = true;
let activeSources: SourceSummary[] = [];
const selectionsBySource: Record<string, string[]> = {};
let mockFragments: FragmentView[] = [];
let deletedFragmentBackup: { frag: FragmentView; idx: number } | null = null;
let mockOutputName = 'Giao_an_Unit_5_Getting_Started_Chuan';
let mockOutputDir = 'D:\\GiaoAn\\BaiGhepMoi';
let fixedBlock103 = false;

function refreshJoinCapabilities(): void {
  for (let i = 0; i < mockFragments.length; i++) {
    const prev = mockFragments[i - 1];
    const cur = mockFragments[i];
    cur.can_join_with_previous = Boolean(i > 0 && prev?.has_table && cur.has_table);
    if (!cur.can_join_with_previous) {
      cur.join_with_previous_table = false;
    }
  }
}

function rebuildMockFragments(): void {
  const rebuilt: FragmentView[] = [];
  for (const src of activeSources) {
    const picked = selectionsBySource[src.id] ?? [];
    if (picked.length === 0) {
      src.selected_fragment_count = 0;
      continue;
    }
    const sample = SAMPLE_DOCS[src.id];
    const hasTbl = picked.some((u) => u.includes(':G'));
    const textLines: string[] = [];
    for (const b of sample.ir.blocks) {
      if (b.type === 'paragraph' && picked.includes(b.id)) {
        const t = b.inlines.map((il) => (il.type === 'text' ? il.text : ' ')).join('');
        textLines.push(t);
      } else if (b.type === 'table' && picked.some((u) => u.startsWith(`${b.id}:`))) {
        textLines.push('[Bảng tiến trình hoạt động dạy và học 3 cột]');
      }
    }
    const full = textLines.join('\n');
    const frag: FragmentView = {
      id: `frag-${src.id}-1`,
      source_id: src.id,
      source_name: src.file_name,
      block_ids: picked,
      include_table_header: true,
      join_with_previous_table: false,
      can_join_with_previous: false,
      has_table: hasTbl,
      has_edits: src.id === 'src-1' && fixedBlock103,
      preview_text: full.slice(0, 170) + (full.length > 170 ? '…' : ''),
      full_text: full,
      content_kind: hasTbl ? 'Đoạn văn & Bảng 3 cột' : 'Đoạn văn bản',
    };
    rebuilt.push(frag);
    src.selected_fragment_count = 1;
  }
  mockFragments = rebuilt;
  refreshJoinCapabilities();
}

function buildMockPreview(): PreviewResponse {
  const blocks: Block[] = [];
  const warnings: QualityWarning[] = [];

  const ranges = mockFragments.map((f) => {
    const sample = SAMPLE_DOCS[f.source_id];
    const fIds: string[] = [];
    if (sample) {
      for (const b of sample.ir.blocks) {
        if (b.type === 'paragraph' && f.block_ids.includes(b.id)) {
          if (b.id === 'b-103' && fixedBlock103) {
            blocks.push(
              makePara(
                'b-103',
                '1. Knowledge: By the end of this lesson, students will gain an overview about Inventions for education and identify key vocabulary related to computers and AI.',
              ),
            );
          } else {
            blocks.push(structuredClone(b));
            if (b.id === 'b-103') {
              warnings.push({
                code: 'W-FRAG-LINE',
                block_id: 'b-103',
                message_vi: 'Đoạn văn có dấu ngắt dòng vụn giữa câu, có thể bấm để Sửa nhanh.',
              });
            }
          }
          fIds.push(b.id);
        } else if (b.type === 'table' && f.block_ids.some((u) => u.startsWith(`${b.id}:`))) {
          blocks.push(structuredClone(b));
          fIds.push(b.id);
        }
      }
    }
    return {
      fragment_id: f.id,
      source_id: f.source_id,
      source_name: f.source_name,
      block_ids: fIds,
    };
  });

  return {
    doc: {
      schema_version: '1.0',
      blocks,
      assets: {},
      lists: {},
      equations: {},
    },
    fragment_ranges: ranges,
    warnings,
    can_undo: fixedBlock103,
    can_redo: false,
    undo_description: fixedBlock103 ? 'Hoàn tác sửa đoạn ngắt dòng' : null,
    estimated_pages: Math.max(1, Math.ceil(blocks.length / 3)),
  };
}

export function getBrowserDemoPaths(): string[] {
  return Object.keys(SAMPLE_DOCS);
}

export async function invokeBrowserMock<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  switch (cmd) {
    case 'get_settings':
      return { config: structuredClone(mockConfig), has_api_key: mockHasKey } as T;
    case 'save_settings':
      mockConfig = structuredClone(args?.config as AppConfig);
      return { config: structuredClone(mockConfig), has_api_key: mockHasKey } as T;
    case 'reset_default_profile':
      return { config: structuredClone(mockConfig), has_api_key: mockHasKey } as T;
    case 'set_api_key':
      mockHasKey = Boolean(args?.apiKey);
      return { config: structuredClone(mockConfig), has_api_key: mockHasKey } as T;
    case 'test_ai_connection':
      await delay(250);
      return 'Kết nối Gemini API ổn định (chế độ xem trước trình duyệt).' as T;
    case 'check_recoverable_session':
      return null as T;
    case 'start_new_session':
      activeSources = [];
      mockFragments = [];
      fixedBlock103 = false;
      Object.keys(selectionsBySource).forEach((k) => delete selectionsBySource[k]);
      return undefined as T;
    case 'set_current_step':
      return undefined as T;
    case 'list_sources':
      return structuredClone(activeSources) as T;
    case 'add_source_files': {
      await delay(260);
      for (const key of Object.keys(SAMPLE_DOCS)) {
        if (!activeSources.some((s) => s.id === key)) {
          activeSources.push(structuredClone(SAMPLE_DOCS[key].summary));
        }
      }
      const res: AddFilesResult = { sources: structuredClone(activeSources), errors: [] };
      return res as T;
    }
    case 'remove_source_file': {
      const sid = String(args?.sourceId ?? '');
      activeSources = activeSources.filter((s) => s.id !== sid);
      delete selectionsBySource[sid];
      rebuildMockFragments();
      return structuredClone(activeSources) as T;
    }
    case 'reorder_source_file': {
      const from = Number(args?.from ?? 0);
      const to = Number(args?.to ?? 0);
      if (from >= 0 && to >= 0 && from < activeSources.length && to < activeSources.length) {
        const [item] = activeSources.splice(from, 1);
        activeSources.splice(to, 0, item);
      }
      return structuredClone(activeSources) as T;
    }
    case 'get_source_document': {
      const sid = String(args?.sourceId ?? 'src-1');
      const sample = SAMPLE_DOCS[sid] ?? SAMPLE_DOCS['src-1'];
      const view: SourceDocumentView = {
        id: sample.summary.id,
        file_name: sample.summary.file_name,
        ir: structuredClone(sample.ir),
        selected_unit_ids: [...(selectionsBySource[sample.summary.id] ?? [])],
        section_ranges: structuredClone(sample.sections),
        warnings: [],
      };
      return view as T;
    }
    case 'set_file_selections': {
      const sid = String(args?.sourceId ?? '');
      const units = (args?.unitIds as string[]) ?? [];
      selectionsBySource[sid] = [...units];
      rebuildMockFragments();
      return structuredClone(mockFragments) as T;
    }
    case 'list_fragments':
      return structuredClone(mockFragments) as T;
    case 'reorder_fragment': {
      const from = Number(args?.from ?? 0);
      const to = Number(args?.to ?? 0);
      if (from >= 0 && to >= 0 && from < mockFragments.length && to < mockFragments.length) {
        const [item] = mockFragments.splice(from, 1);
        mockFragments.splice(to, 0, item);
      }
      refreshJoinCapabilities();
      return structuredClone(mockFragments) as T;
    }
    case 'delete_fragment': {
      const fid = String(args?.fragmentId ?? '');
      const idx = mockFragments.findIndex((f) => f.id === fid);
      if (idx >= 0) {
        const [removed] = mockFragments.splice(idx, 1);
        deletedFragmentBackup = { frag: removed, idx };
      }
      refreshJoinCapabilities();
      return structuredClone(mockFragments) as T;
    }
    case 'undo_delete_fragment': {
      if (deletedFragmentBackup) {
        mockFragments.splice(deletedFragmentBackup.idx, 0, deletedFragmentBackup.frag);
        deletedFragmentBackup = null;
      }
      refreshJoinCapabilities();
      return structuredClone(mockFragments) as T;
    }
    case 'set_fragment_options': {
      const fid = String(args?.fragmentId ?? '');
      const f = mockFragments.find((x) => x.id === fid);
      if (f) {
        f.include_table_header = Boolean(args?.includeTableHeader);
        f.join_with_previous_table = Boolean(args?.joinWithPreviousTable);
      }
      return structuredClone(mockFragments) as T;
    }
    case 'get_output_spec':
    case 'update_output_spec': {
      if (cmd === 'update_output_spec') {
        mockOutputName = String(args?.name ?? mockOutputName);
        mockOutputDir = String(args?.dir ?? mockOutputDir);
      }
      const forbidden = /[<>:"/\\|?*]/;
      const nameError = !mockOutputName.trim()
        ? 'Tên file không được để trống.'
        : forbidden.test(mockOutputName)
          ? 'Tên file không được chứa các ký tự đặc biệt: \\ / : * ? " < > |'
          : null;
      const out: OutputSpecView = {
        output_name: mockOutputName,
        output_dir: mockOutputDir,
        name_error: nameError,
        duplicate_warning: null,
        dir_writable: true,
      };
      return out as T;
    }
    case 'compose_preview':
      await delay(220);
      return buildMockPreview() as T;
    case 'undo_edit':
    case 'revert_fragment':
      fixedBlock103 = false;
      rebuildMockFragments();
      return buildMockPreview() as T;
    case 'redo_edit':
      fixedBlock103 = true;
      rebuildMockFragments();
      return buildMockPreview() as T;
    case 'check_ai_availability': {
      const avail: AiAvailability = {
        online: true,
        has_api_key: mockHasKey,
        remaining_quota: Math.max(0, mockConfig.ai_daily_limit - mockConfig.ai_used_today),
        reason_vi: null,
      };
      return avail as T;
    }
    case 'apply_local_fix':
    case 'request_ai_fix': {
      await delay(cmd === 'request_ai_fix' ? 650 : 240);
      const beforePreview = buildMockPreview();
      const selIds = new Set((args?.blockIds as string[]) ?? []);
      const beforeBlocks = beforePreview.doc.blocks.filter((b) => selIds.has(b.id));
      fixedBlock103 = true;
      rebuildMockFragments();
      const afterPreview = buildMockPreview();
      const afterBlocks = afterPreview.doc.blocks.filter((b) => selIds.has(b.id));
      const res: FixResult = {
        applied: true,
        status: 'ok',
        summary_vi: 'Đã nối mượt các dòng bị ngắt vụn và chuẩn hóa khoảng cách câu.',
        before_blocks: beforeBlocks.length > 0 ? beforeBlocks : afterPreview.doc.blocks.slice(0, 1),
        after_blocks: afterBlocks.length > 0 ? afterBlocks : afterPreview.doc.blocks.slice(0, 1),
        preview: afterPreview,
      };
      return res as T;
    }
    case 'export_docx': {
      await delay(360);
      const res: ExportResult = {
        saved_path: `${mockOutputDir}\\${mockOutputName}.docx`,
        saved_dir: mockOutputDir,
        auto_opened: false,
      };
      return res as T;
    }
    default:
      return undefined as T;
  }
}

export type { SettingsView };
