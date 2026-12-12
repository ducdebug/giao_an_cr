import { assetSrc } from './api';
import { icons } from './icons';
import type {
  Block,
  FragmentRange,
  Inline,
  IrDocument,
  ListDef,
  Paragraph,
  QualityWarning,
  Table,
} from './types';

export function escapeHtml(raw: string): string {
  return raw
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;')
    .replace(/'/g, '&#39;');
}

export function computeAtomicRowGroups(table: Table): Array<[number, number]> {
  const groups: Array<[number, number]> = [];
  const n = table.rows.length;
  if (n === 0) return groups;
  let start = 0;
  for (let i = 0; i < n; i++) {
    const nextRow = table.rows[i + 1];
    const nextHasContinue =
      nextRow !== undefined && nextRow.cells.some((c) => c.v_merge === 'continue');
    if (i === n - 1 || !nextHasContinue) {
      groups.push([start, i]);
      start = i + 1;
    }
  }
  return groups;
}

function renderInlines(inlines: Inline[], doc: IrDocument): string {
  return inlines
    .map((il) => {
      switch (il.type) {
        case 'text': {
          let html = escapeHtml(il.text);
          const m = il.marks;
          if (m?.bold) html = `<strong>${html}</strong>`;
          if (m?.italic) html = `<em>${html}</em>`;
          if (m?.underline) html = `<u>${html}</u>`;
          if (m?.strike) html = `<s>${html}</s>`;
          if (m?.superscript) html = `<sup>${html}</sup>`;
          if (m?.subscript) html = `<sub>${html}</sub>`;
          if (m?.highlight) {
            html = `<mark style="background:${mapHighlightColor(m.highlight)};padding:0 2px;border-radius:3px;">${html}</mark>`;
          }
          return html;
        }
        case 'line_break':
          return '<br />';
        case 'tab':
          return '&emsp;&emsp;';
        case 'inline_image': {
          const asset = doc.assets[il.asset_id];
          if (!asset) return `<span class="ir-placeholder">${icons.imagePlaceholder(15)} Hình ảnh</span>`;
          if (
            asset.mime === 'image/x-emf' ||
            asset.mime === 'image/x-wmf' ||
            asset.mime === 'image/tiff'
          ) {
            return `<span class="ir-placeholder">${icons.imagePlaceholder(15)} Hình – vẫn giữ nguyên trong file Word</span>`;
          }
          const src = assetSrc(asset.bytes_path);
          const wPx = Math.max(24, Math.min(540, Math.round(il.width_emu / 9525)));
          return `<img src="${escapeHtml(src)}" alt="${escapeHtml(il.alt ?? '')}" style="max-width:${wPx}px;vertical-align:middle;border-radius:4px;" />`;
        }
        case 'inline_equation': {
          const eq = doc.equations[il.eq_id];
          const txt = eq?.linear_text || 'f(x)';
          return `<span class="ir-equation" title="Công thức toán">${escapeHtml(txt)}</span>`;
        }
        case 'link': {
          const inner = renderInlines(il.children, doc);
          return `<span style="color:#1d4ed8;text-decoration:underline" title="${escapeHtml(il.url)}">${inner}</span>`;
        }
        case 'symbol': {
          const ch = String.fromCharCode(il.char_code);
          return `<span style="font-family:'${escapeHtml(il.font)}',serif">${escapeHtml(ch)}</span>`;
        }
      }
    })
    .join('');
}

function mapHighlightColor(hl: string): string {
  const map: Record<string, string> = {
    yellow: '#fef08a',
    green: '#bbf7d0',
    cyan: '#a5f3fc',
    magenta: '#f5d0fe',
    blue: '#bfdbfe',
    red: '#fecaca',
    lightGray: '#e2e8f0',
  };
  return map[hl] ?? '#fef08a';
}

function renderParagraphContent(
  p: Paragraph,
  doc: IrDocument,
  listCounters: Map<string, number>,
): string {
  const alignStyle = `text-align:${p.align}`;
  const inner = renderInlines(p.inlines, doc) || '&nbsp;';
  let prefix = '';

  if (p.list) {
    const key = `${p.list.list_id}:${p.list.level}`;
    const def: ListDef | undefined = doc.lists[p.list.list_id];
    const lvl = def?.levels[p.list.level];
    const nextVal = (listCounters.get(key) ?? (lvl?.start ?? 1) - 1) + 1;
    listCounters.set(key, nextVal);
    const padPx = (p.list.level + 1) * 18;
    const marker = formatListMarker(lvl?.format ?? 'decimal', lvl?.bullet_char, nextVal);
    prefix = `<span style="display:inline-block;min-width:${padPx}px;font-weight:700;margin-right:6px;">${escapeHtml(marker)}</span>`;
  }

  switch (p.role) {
    case 'title':
      return `<div style="${alignStyle};font-size:1.25em;font-weight:800;margin:6px 0;">${prefix}${inner}</div>`;
    case 'heading1':
      return `<div style="${alignStyle};font-size:1.12em;font-weight:800;margin:6px 0;">${prefix}${inner}</div>`;
    case 'heading2':
      return `<div style="${alignStyle};font-size:1.05em;font-weight:700;font-style:italic;margin:4px 0;">${prefix}${inner}</div>`;
    case 'heading3':
      return `<div style="${alignStyle};font-style:italic;margin:4px 0;">${prefix}${inner}</div>`;
    default:
      return `<div style="${alignStyle};margin:3px 0;">${prefix}${inner}</div>`;
  }
}

function formatListMarker(
  format: string,
  bulletChar: string | null | undefined,
  n: number,
): string {
  switch (format) {
    case 'bullet':
      return bulletChar || '•';
    case 'lower_letter':
      return `${String.fromCharCode(97 + ((n - 1) % 26))}.`;
    case 'upper_letter':
      return `${String.fromCharCode(65 + ((n - 1) % 26))}.`;
    case 'lower_roman':
      return `${toRoman(n).toLowerCase()}.`;
    case 'upper_roman':
      return `${toRoman(n)}.`;
    default:
      return `${n}.`;
  }
}

function toRoman(num: number): string {
  const pairs: Array<[number, string]> = [
    [10, 'X'],
    [9, 'IX'],
    [5, 'V'],
    [4, 'IV'],
    [1, 'I'],
  ];
  let n = Math.max(1, num);
  let res = '';
  for (const [val, sym] of pairs) {
    while (n >= val) {
      res += sym;
      n -= val;
    }
  }
  return res;
}

function renderInnerBlocks(
  blocks: Block[],
  doc: IrDocument,
  listCounters: Map<string, number>,
): string {
  return blocks
    .map((b) => {
      switch (b.type) {
        case 'paragraph':
          return renderParagraphContent(b, doc, listCounters);
        case 'image':
          return renderImageHtml(b.asset_id, b.width_emu, b.alt, doc);
        case 'equation':
          return `<div class="ir-equation">${escapeHtml(b.linear_text || 'Công thức')}</div>`;
        case 'placeholder':
          return `<div class="ir-placeholder">${icons.alertTriangle(16)} <span>${escapeHtml(b.text_extract)}</span></div>`;
        case 'page_break':
          return '<hr style="border:none;border-top:1.5px dashed #94a3b8;margin:12px 0;" />';
        case 'table':
          return renderPlainTable(b, doc, listCounters);
      }
    })
    .join('');
}

function renderImageHtml(
  assetId: string,
  widthEmu: number,
  alt: string | null | undefined,
  doc: IrDocument,
): string {
  const asset = doc.assets[assetId];
  if (!asset) {
    return `<div class="ir-placeholder">${icons.imagePlaceholder(16)} <span>Hình ảnh</span></div>`;
  }
  if (
    asset.mime === 'image/x-emf' ||
    asset.mime === 'image/x-wmf' ||
    asset.mime === 'image/tiff'
  ) {
    return `<div class="ir-placeholder">${icons.imagePlaceholder(16)} <span>Hình minh họa – vẫn có đầy đủ trong file Word</span></div>`;
  }
  const src = assetSrc(asset.bytes_path);
  const wPx = Math.max(40, Math.min(620, Math.round(widthEmu / 9525)));
  return `<img class="ir-img" src="${escapeHtml(src)}" alt="${escapeHtml(alt ?? '')}" style="max-width:${wPx}px;" />`;
}

/** Tính rowspan thực cho các ô `v_merge === 'restart'` trong bảng. */
function computeRowSpans(table: Table): Map<string, number> {
  const spans = new Map<string, number>();
  const numCols = table.grid_cols.length;
  const openAtCol: Array<{ cellId: string; count: number } | null> = new Array(numCols).fill(null);

  for (const row of table.rows) {
    let col = 0;
    for (const cell of row.cells) {
      if (cell.v_merge === 'restart') {
        openAtCol[col] = { cellId: cell.id, count: 1 };
        spans.set(cell.id, 1);
      } else if (cell.v_merge === 'continue') {
        const active = openAtCol[col];
        if (active) {
          active.count += 1;
          spans.set(active.cellId, active.count);
        }
      } else {
        openAtCol[col] = null;
      }
      col += cell.grid_span;
    }
  }
  return spans;
}

function renderPlainTable(
  table: Table,
  doc: IrDocument,
  listCounters: Map<string, number>,
): string {
  const rowSpans = computeRowSpans(table);
  const totalGrid = table.grid_cols.reduce((a, b) => a + b, 0) || 1;
  const colgroup = table.grid_cols
    .map((w) => `<col style="width:${((w / totalGrid) * 100).toFixed(2)}%" />`)
    .join('');

  const rowsHtml = table.rows
    .map((row, rIdx) => {
      const isHeader = rIdx < table.header_rows;
      const cellsHtml = row.cells
        .filter((c) => c.v_merge !== 'continue')
        .map((c) => {
          const rs = rowSpans.get(c.id) ?? 1;
          const tag = isHeader ? 'th' : 'td';
          const bg = c.shading
            ? `background:rgb(${c.shading.r},${c.shading.g},${c.shading.b});`
            : isHeader
              ? 'background:#f1f5f9;'
              : '';
          const va = `vertical-align:${c.v_align};`;
          return `<${tag} colspan="${c.grid_span}" rowspan="${rs}" style="${bg}${va}">${renderInnerBlocks(c.blocks, doc, listCounters)}</${tag}>`;
        })
        .join('');
      return `<tr>${cellsHtml}</tr>`;
    })
    .join('');

  return `<table class="ir-table"><colgroup>${colgroup}</colgroup><tbody>${rowsHtml}</tbody></table>`;
}

export function renderSelectTableBtnContent(allSelected: boolean): string {
  return allSelected
    ? `${icons.close(15)} <span>Bỏ chọn cả bảng</span>`
    : `${icons.check(15)} <span>Chọn cả bảng</span>`;
}

/** Render tài liệu ở Bước 2 (hỗ trợ cập nhật chọn tức thì tại chỗ mà không reset vị trí cuộn). */
export function renderStep2Document(
  doc: IrDocument,
  selectedUnits: Set<string>,
  sectionRanges: Record<string, string[]>,
): string {
  if (doc.blocks.length === 0) {
    return `<div class="ir-placeholder">${icons.alertTriangle(17)} <span>File này không có nội dung nào để lấy.</span></div>`;
  }
  const listCounters = new Map<string, number>();

  return doc.blocks
    .map((block) => {
      if (block.type === 'table') {
        const groups = computeAtomicRowGroups(block);
        const rowSpans = computeRowSpans(block);
        const totalGrid = block.grid_cols.reduce((a, b) => a + b, 0) || 1;
        const colgroup =
          '<col style="width:46px" />' +
          block.grid_cols
            .map((w) => `<col style="width:${((w / totalGrid) * 100).toFixed(2)}%" />`)
            .join('');

        const allSelected =
          groups.length > 0 &&
          groups.every((_, gIdx) => selectedUnits.has(`${block.id}:G${gIdx}`));

        const bodiesHtml = groups
          .map(([startRow, endRow], gIdx) => {
            const unitId = `${block.id}:G${gIdx}`;
            const isSel = selectedUnits.has(unitId);
            const groupRows = block.rows.slice(startRow, endRow + 1);
            const groupSpan = groupRows.length;

            const rowsHtml = groupRows
              .map((row, localIdx) => {
                const globalIdx = startRow + localIdx;
                const isHeader = globalIdx < block.header_rows;
                const checkCell =
                  localIdx === 0
                    ? `<td class="row-check-col" rowspan="${groupSpan}"><span class="row-check-box">${icons.check(14)}</span></td>`
                    : '';
                const cellsHtml = row.cells
                  .filter((c) => c.v_merge !== 'continue')
                  .map((c) => {
                    const rs = rowSpans.get(c.id) ?? 1;
                    const tag = isHeader ? 'th' : 'td';
                    const bg = c.shading
                      ? `background:rgb(${c.shading.r},${c.shading.g},${c.shading.b});`
                      : isHeader
                        ? 'background:#f8fafc;'
                        : '';
                    return `<${tag} colspan="${c.grid_span}" rowspan="${rs}" style="${bg}vertical-align:${c.v_align};">${renderInnerBlocks(c.blocks, doc, listCounters)}</${tag}>`;
                  })
                  .join('');
                return `<tr>${checkCell}${cellsHtml}</tr>`;
              })
              .join('');

            return `<tbody class="atomic-group ${isSel ? 'selected' : ''}" data-unit-id="${escapeHtml(unitId)}" data-table-id="${escapeHtml(block.id)}">${rowsHtml}</tbody>`;
          })
          .join('');

        return `<div class="ir-table-container">
          <div class="ir-table-actions">
            <span class="ir-table-meta">
              ${icons.table(16)}
              <span>Bảng ${block.grid_cols.length} cột • ${block.rows.length} hàng (bấm hàng để chọn cụm hàng nguyên vẹn)</span>
            </span>
            <button type="button" class="btn btn-sm" data-select-table="${escapeHtml(block.id)}">
              ${renderSelectTableBtnContent(allSelected)}
            </button>
          </div>
          <table class="ir-table"><colgroup>${colgroup}</colgroup>${bodiesHtml}</table>
        </div>`;
      }

      const unitId = block.id;
      const isSel = selectedUnits.has(unitId);
      const hasSectionBtn = Boolean(sectionRanges[unitId] && sectionRanges[unitId].length > 1);
      const sectionBtnHtml = hasSectionBtn
        ? `<button type="button" class="btn btn-sm section-pick-btn" data-select-section="${escapeHtml(unitId)}">${icons.layers(15)} <span>Chọn cả mục này</span></button>`
        : '';

      const innerHtml = renderInnerBlocks([block], doc, listCounters);
      return `<div class="ir-block-wrap ${isSel ? 'selected' : ''}" data-unit-id="${escapeHtml(unitId)}">
        <span class="block-check-gutter">${icons.check(15)}</span>
        ${sectionBtnHtml}
        ${innerHtml}
      </div>`;
    })
    .join('');
}

const SOURCE_COLORS = ['#1d4ed8', '#047857', '#6d28d9', '#b45309', '#be123c'];

export function sourceColor(index: number): string {
  return SOURCE_COLORS[index % SOURCE_COLORS.length];
}

/** Render tài liệu ở Bước 4 Preview (mô phỏng trang A4, nhãn nguồn gốc, cảnh báo, chọn vùng sửa AI). */
export function renderStep4Preview(
  doc: IrDocument,
  fragmentRanges: FragmentRange[],
  warnings: QualityWarning[],
  sourceIndexById: Map<string, number>,
  showOrigins: boolean,
  selectedBlockIds: Set<string>,
  recentlyFixedIds: Set<string>,
): string {
  const listCounters = new Map<string, number>();
  const blockMap = new Map<string, Block>();
  for (const b of doc.blocks) {
    blockMap.set(b.id, b);
  }
  const warningByBlock = new Map<string, QualityWarning[]>();
  for (const w of warnings) {
    const arr = warningByBlock.get(w.block_id) ?? [];
    arr.push(w);
    warningByBlock.set(w.block_id, arr);
  }

  return fragmentRanges
    .map((range, rIdx) => {
      const color = sourceColor(sourceIndexById.get(range.source_id) ?? rIdx);
      const blocksHtml = range.block_ids
        .map((bid) => {
          const b = blockMap.get(bid);
          if (!b) return '';
          const isAiSel = selectedBlockIds.has(bid);
          const isFixed = recentlyFixedIds.has(bid);
          const cls = [
            'ir-block-wrap',
            isAiSel ? 'ai-selected' : '',
            !isAiSel && isFixed ? 'ai-fixed' : '',
          ]
            .filter(Boolean)
            .join(' ');

          const blockWarns = warningByBlock.get(bid) ?? [];
          const warnHtml = blockWarns
            .map(
              (w) =>
                `<div class="warn-text" style="margin-bottom:6px;font-family:var(--font-sans);">${icons.alertTriangle(15)} <span>${escapeHtml(w.message_vi)}</span></div>`,
            )
            .join('');

          const content = renderInnerBlocks([b], doc, listCounters);
          return `<div class="${cls}" data-preview-block-id="${escapeHtml(bid)}" data-fragment-id="${escapeHtml(range.fragment_id)}">
            ${warnHtml}
            ${content}
          </div>`;
        })
        .join('');

      if (!showOrigins) {
        return `<div id="frag-${escapeHtml(range.fragment_id)}">${blocksHtml}</div>`;
      }

      return `<div id="frag-${escapeHtml(range.fragment_id)}" class="frag-stripe" style="border-left-color:${color};">
        <div class="frag-origin-tag" style="background:${color};">Phần ${rIdx + 1} • ${escapeHtml(range.source_name)}</div>
        ${blocksHtml}
      </div>`;
    })
    .join('');
}

/** Render danh sách block cho hộp thoại "Xem trước/sau" (FR-4-A-11). */
export function renderBlocksPreview(blocks: Block[], doc: IrDocument): string {
  const listCounters = new Map<string, number>();
  return renderInnerBlocks(blocks, doc, listCounters);
}
