export interface UiError {
  code: string;
  message_vi: string;
}

export interface Marks {
  bold?: boolean;
  italic?: boolean;
  underline?: boolean;
  strike?: boolean;
  superscript?: boolean;
  subscript?: boolean;
  highlight?: string | null;
}

export type Inline =
  | { type: 'text'; text: string; marks?: Marks }
  | { type: 'line_break' }
  | { type: 'tab' }
  | {
      type: 'inline_image';
      asset_id: string;
      width_emu: number;
      height_emu: number;
      alt?: string | null;
    }
  | { type: 'inline_equation'; eq_id: string }
  | { type: 'link'; url: string; children: Inline[] }
  | { type: 'symbol'; font: string; char_code: number };

export interface ListRef {
  list_id: string;
  level: number;
}

export interface Paragraph {
  id: string;
  role: 'normal' | 'title' | 'heading1' | 'heading2' | 'heading3';
  align: 'left' | 'center' | 'right' | 'justify';
  list?: ListRef | null;
  inlines: Inline[];
  origin?: string | null;
}

export interface RgbColor {
  r: number;
  g: number;
  b: number;
}

export interface Cell {
  id: string;
  grid_span: number;
  v_merge: 'none' | 'restart' | 'continue';
  v_align: 'top' | 'center' | 'bottom';
  shading?: RgbColor | null;
  blocks: Block[];
}

export interface Row {
  id: string;
  cells: Cell[];
  cant_split: boolean;
}

export interface Table {
  id: string;
  grid_cols: number[];
  header_rows: number;
  rows: Row[];
}

export interface ImageBlock {
  id: string;
  asset_id: string;
  width_emu: number;
  height_emu: number;
  alt?: string | null;
}

export interface EquationBlock {
  id: string;
  eq_id: string;
  omml: string;
  linear_text: string;
}

export interface PlaceholderBlock {
  id: string;
  kind: string;
  text_extract: string;
  raw_ref?: string | null;
}

export type Block =
  | ({ type: 'paragraph' } & Paragraph)
  | ({ type: 'table' } & Table)
  | ({ type: 'image' } & ImageBlock)
  | ({ type: 'equation' } & EquationBlock)
  | { type: 'page_break'; id: string }
  | ({ type: 'placeholder' } & PlaceholderBlock);

export interface Asset {
  id: string;
  mime: string;
  sha256: string;
  bytes_path: string;
  px_w: number;
  px_h: number;
}

export interface ListLevel {
  format: 'decimal' | 'lower_letter' | 'upper_letter' | 'lower_roman' | 'upper_roman' | 'bullet';
  bullet_char?: string | null;
  start: number;
}

export interface ListDef {
  id: string;
  levels: ListLevel[];
}

export interface EquationData {
  eq_id: string;
  omml: string;
  linear_text: string;
}

export interface IrDocument {
  schema_version: string;
  blocks: Block[];
  assets: Record<string, Asset>;
  lists: Record<string, ListDef>;
  equations: Record<string, EquationData>;
}

export interface ReadWarning {
  code: string;
  block_id?: string | null;
  message_vi: string;
}

export interface QualityWarning {
  code: string;
  block_id: string;
  message_vi: string;
}

export interface SourceSummary {
  id: string;
  file_name: string;
  original_path: string;
  estimated_pages: number;
  selected_fragment_count: number;
  warnings: ReadWarning[];
}

export interface SourceDocumentView {
  id: string;
  file_name: string;
  ir: IrDocument;
  selected_unit_ids: string[];
  section_ranges: Record<string, string[]>;
  warnings: ReadWarning[];
}

export interface FragmentView {
  id: string;
  source_id: string;
  source_name: string;
  block_ids: string[];
  include_table_header: boolean;
  join_with_previous_table: boolean;
  can_join_with_previous: boolean;
  has_table: boolean;
  has_edits: boolean;
  preview_text: string;
  full_text: string;
  content_kind: string;
}

export interface FragmentRange {
  fragment_id: string;
  source_id: string;
  source_name: string;
  block_ids: string[];
}

export interface PreviewResponse {
  doc: IrDocument;
  fragment_ranges: FragmentRange[];
  warnings: QualityWarning[];
  can_undo: boolean;
  can_redo: boolean;
  undo_description?: string | null;
  redo_description?: string | null;
  estimated_pages: number;
}

export interface RecoverableSessionSummary {
  session_id: string;
  output_name: string;
  source_count: number;
  fragment_count: number;
  current_step: number;
  updated_at: string;
}

export interface NormalizationProfile {
  page_width_cm: number;
  page_height_cm: number;
  margin_top_cm: number;
  margin_bottom_cm: number;
  margin_left_cm: number;
  margin_right_cm: number;
  body_font: string;
  body_font_size_pt: number;
  table_font_size_pt: number;
  line_spacing: number;
  space_after_pt: number;
  table_space_after_pt: number;
  ipa_fallback_font: string;
  max_image_height_cm: number;
  strip_page_breaks: boolean;
  author: string;
}

export interface AppConfig {
  ui_font_scale: number;
  pronoun: string;
  default_output_dir: string;
  last_open_dir: string;
  auto_open_after_export: boolean;
  profile: NormalizationProfile;
  ai_provider: string;
  ai_endpoint: string;
  ai_model: string;
  ai_timeout_secs: number;
  ai_daily_limit: number;
  ai_used_today: number;
  ai_usage_date: string;
  ai_consent_given: boolean;
}

export interface SettingsView {
  config: AppConfig;
  has_api_key: boolean;
}

export interface AddFilesResult {
  sources: SourceSummary[];
  errors: UiError[];
  limit_notice?: string | null;
}

export interface OutputSpecView {
  output_name: string;
  output_dir: string;
  name_error?: string | null;
  duplicate_warning?: string | null;
  dir_writable: boolean;
}

export interface FixResult {
  applied: boolean;
  status: string;
  summary_vi: string;
  before_blocks: Block[];
  after_blocks: Block[];
  preview: PreviewResponse;
}

export interface ExportResult {
  saved_path: string;
  saved_dir: string;
  auto_opened: boolean;
  open_fallback_message?: string | null;
}

export interface AiAvailability {
  online: boolean;
  has_api_key: boolean;
  remaining_quota: number;
  reason_vi?: string | null;
}
