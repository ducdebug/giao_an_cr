/**
 * Bộ biểu tượng SVG hình học chuẩn Precision Minimalism (nét 2px đồng nhất, offline 100%).
 */

function svgWrap(inner: string, size = 18, extraClass = ''): string {
  const cls = ['ui-icon', extraClass].filter(Boolean).join(' ');
  return `<span class="${cls}" aria-hidden="true"><svg width="${size}" height="${size}" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">${inner}</svg></span>`;
}

export const icons = {
  brandLogo: (size = 20) =>
    svgWrap(
      '<path d="M4 19.5v-15A2.5 2.5 0 0 1 6.5 2H19a1 1 0 0 1 1 1v18a1 1 0 0 1-1 1H6.5a2.5 2.5 0 0 1 0-5H20"/><path d="M9 7h6"/><path d="M9 11h4"/>',
      size,
    ),
  plusFile: (size = 17) =>
    svgWrap(
      '<path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8z"/><polyline points="14 2 14 8 20 8"/><line x1="12" y1="18" x2="12" y2="12"/><line x1="9" y1="15" x2="15" y2="15"/>',
      size,
    ),
  helpCircle: (size = 17) =>
    svgWrap(
      '<circle cx="12" cy="12" r="10"/><path d="M9.09 9a3 3 0 0 1 5.83 1c0 2-3 3-3 3"/><line x1="12" y1="17" x2="12.01" y2="17"/>',
      size,
    ),
  settingsGear: (size = 17) =>
    svgWrap(
      '<circle cx="12" cy="12" r="3"/><path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 0 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 0 1-4 0v-.09A1.65 1.65 0 0 0 9 19.4a1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 0 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 0 1 0-4h.09A1.65 1.65 0 0 0 4.6 9a1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 0 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33H9a1.65 1.65 0 0 0 1-1.51V3a2 2 0 0 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 0 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82V9a1.65 1.65 0 0 0 1.51 1H21a2 2 0 0 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z"/>',
      size,
    ),
  check: (size = 16) =>
    svgWrap('<path d="M20 6 9 17l-5-5" stroke-width="2.6"/>', size),
  checkLg: (size = 38) =>
    svgWrap('<path d="M20 6 9 17l-5-5" stroke-width="2.5"/>', size),
  folderOpen: (size = 20) =>
    svgWrap(
      '<path d="m6 14 1.5-2.9A2 2 0 0 1 9.24 10H20a2 2 0 0 1 1.94 2.5l-1.54 6a2 2 0 0 1-1.95 1.5H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h3.9a2 2 0 0 1 1.69.9l.81 1.2a2 2 0 0 0 1.67.9H18a2 2 0 0 1 2 2v2"/>',
      size,
    ),
  fileDoc: (size = 18) =>
    svgWrap(
      '<path d="M14.5 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7.5L14.5 2z"/><polyline points="14 2 14 8 20 8"/><line x1="8" y1="13" x2="16" y2="13"/><line x1="8" y1="17" x2="13" y2="17"/>',
      size,
    ),
  shieldCheck: (size = 17) =>
    svgWrap(
      '<path d="M12 22s8-4 8-10V5l-8-3-8 3v7c0 6 8 10 8 10z"/><path d="m9 12 2 2 4-4"/>',
      size,
    ),
  arrowUp: (size = 16) =>
    svgWrap('<path d="m18 15-6-6-6 6"/>', size),
  arrowDown: (size = 16) =>
    svgWrap('<path d="m6 9 6 6 6-6"/>', size),
  arrowLeft: (size = 18) =>
    svgWrap('<path d="m15 18-6-6 6-6"/><path d="M9 12h10" opacity="0"/>', size, 'nav-arrow'),
  arrowRight: (size = 18) =>
    svgWrap('<path d="m9 18 6-6-6-6"/>', size, 'nav-arrow'),
  close: (size = 16) =>
    svgWrap('<path d="M18 6 6 18"/><path d="m6 6 12 12"/>', size),
  trash: (size = 16) =>
    svgWrap(
      '<path d="M3 6h18"/><path d="M19 6v14c0 1-1 2-2 2H7c-1 0-2-1-2-2V6"/><path d="M8 6V4c0-1 1-2 2-2h4c1 0 2 1 2 2v2"/>',
      size,
    ),
  undo: (size = 17) =>
    svgWrap('<path d="M3 7v6h6"/><path d="M21 17a9 9 0 0 0-9-9 9 9 0 0 0-6 2.3L3 13"/>', size),
  redo: (size = 17) =>
    svgWrap('<path d="M21 7v6h-6"/><path d="M3 17a9 9 0 0 1 9-9 9 9 0 0 1 6 2.3l3 2.7"/>', size),
  zoomIn: (size = 16) =>
    svgWrap(
      '<circle cx="11" cy="11" r="8"/><line x1="21" y1="21" x2="16.65" y2="16.65"/><line x1="11" y1="8" x2="11" y2="14"/><line x1="8" y1="11" x2="14" y2="11"/>',
      size,
    ),
  zoomOut: (size = 16) =>
    svgWrap(
      '<circle cx="11" cy="11" r="8"/><line x1="21" y1="21" x2="16.65" y2="16.65"/><line x1="8" y1="11" x2="14" y2="11"/>',
      size,
    ),
  table: (size = 17) =>
    svgWrap(
      '<rect x="3" y="3" width="18" height="18" rx="2"/><line x1="3" y1="9" x2="21" y2="9"/><line x1="3" y1="15" x2="21" y2="15"/><line x1="9" y1="3" x2="9" y2="21"/>',
      size,
    ),
  layers: (size = 16) =>
    svgWrap(
      '<polygon points="12 2 2 7 12 12 22 7 12 2"/><polyline points="2 17 12 22 22 17"/><polyline points="2 12 12 17 22 12"/>',
      size,
    ),
  grip: (size = 16) =>
    svgWrap(
      '<circle cx="9" cy="6" r="1.2" fill="currentColor"/><circle cx="15" cy="6" r="1.2" fill="currentColor"/><circle cx="9" cy="12" r="1.2" fill="currentColor"/><circle cx="15" cy="12" r="1.2" fill="currentColor"/><circle cx="9" cy="18" r="1.2" fill="currentColor"/><circle cx="15" cy="18" r="1.2" fill="currentColor"/>',
      size,
    ),
  linkBridge: (size = 17) =>
    svgWrap(
      '<path d="M10 13a5 5 0 0 0 7.54.54l3-3a5 5 0 0 0-7.07-7.07l-1.72 1.71"/><path d="M14 11a5 5 0 0 0-7.54-.54l-3 3a5 5 0 0 0 7.07 7.07l1.71-1.71"/>',
      size,
    ),
  chevronDown: (size = 16) =>
    svgWrap('<polyline points="6 9 12 15 18 9"/>', size),
  chevronUp: (size = 16) =>
    svgWrap('<polyline points="18 15 12 9 6 15"/>', size),
  sparkles: (size = 18) =>
    svgWrap(
      '<path d="m12 3-1.9 5.8a2 2 0 0 1-1.3 1.3L3 12l5.8 1.9a2 2 0 0 1 1.3 1.3L12 21l1.9-5.8a2 2 0 0 1 1.3-1.3L21 12l-5.8-1.9a2 2 0 0 1-1.3-1.3L12 3Z"/><path d="M5 3v4"/><path d="M3 5h4"/>',
      size,
    ),
  bolt: (size = 18) =>
    svgWrap('<polygon points="13 2 3 14 12 14 11 22 21 10 12 10 13 2"/>', size),
  alertTriangle: (size = 17) =>
    svgWrap(
      '<path d="m21.73 18-8-14a2 2 0 0 0-3.48 0l-8 14A2 2 0 0 0 4 21h16a2 2 0 0 0 1.73-3Z"/><line x1="12" y1="9" x2="12" y2="13"/><line x1="12" y1="17" x2="12.01" y2="17"/>',
      size,
    ),
  downloadWord: (size = 19) =>
    svgWrap(
      '<path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"/><polyline points="7 10 12 15 17 10"/><line x1="12" y1="15" x2="12" y2="3"/>',
      size,
    ),
  compareDiff: (size = 16) =>
    svgWrap(
      '<rect x="3" y="3" width="7" height="18" rx="1.5"/><rect x="14" y="3" width="7" height="18" rx="1.5"/>',
      size,
    ),
  imagePlaceholder: (size = 16) =>
    svgWrap(
      '<rect x="3" y="3" width="18" height="18" rx="2"/><circle cx="8.5" cy="8.5" r="1.5"/><polyline points="21 15 16 10 5 21"/>',
      size,
    ),
  key: (size = 16) =>
    svgWrap(
      '<circle cx="7.5" cy="15.5" r="5.5"/><path d="m21 2-9.6 9.6"/><path d="m15.5 7.5 3 3L22 7l-3-3"/>',
      size,
    ),
  archiveBox: (size = 16) =>
    svgWrap(
      '<rect x="2" y="3" width="20" height="5" rx="1"/><path d="M4 8v11a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8"/><path d="M10 12h4"/>',
      size,
    ),
  uploadFile: (size = 20) =>
    svgWrap(
      '<path d="M14.5 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7.5L14.5 2z"/><polyline points="14 2 14 8 20 8"/><path d="M12 12v6"/><path d="m9 15 3-3 3 3"/>',
      size,
    ),
  checkCircle: (size = 15) =>
    svgWrap(
      '<circle cx="12" cy="12" r="9"/><path d="m9 12 2 2 4-4"/>',
      size,
    ),
};
