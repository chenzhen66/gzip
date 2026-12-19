import {
  api,
  basename,
  dirname,
  joinPath,
  stripArchiveExt,
  fmtSize,
  fmtDate,
  fmtRelative,
  fmtDuration,
  fmtElapsed,
  fmtPercent,
  savingsText,
  FORMAT_COLORS,
  CREATE_FORMATS,
  LEVEL_OPTIONS,
  ZIP_METHODS,
  SPLIT_OPTIONS,
  errCode,
  errMessage,
  isAppError,
  onJobProgress,
  onJobDone,
  onJobError,
  onOpenArchives,
  onFileDrop,
  openDialog,
  saveDialog,
  extOf,
  type ArchiveListing,
  type ArchiveEntryInfo,
  type PreviewResult,
  type ExtractSummary,
  type CompressSummary,
  type AddSummary,
  type ProgressUpdate,
  type FormatInfo,
  type RecentItem,
  type Prefs,
  type Library,
  type StatInfo,
  type AppInfo,
  type ExtractRequest,
  type CompressRequest,
} from './api';
import { icon, hydrateIcons, fileIconSpec } from './icons';
import { getCurrentWindow } from '@tauri-apps/api/window';
import './styles.css';

const CURRENT_WINDOW = getCurrentWindow();
const URL_PARAMS = new URLSearchParams(window.location.search);
const ARCHIVE_WINDOW = URL_PARAMS.get('view') === 'archive' || URL_PARAMS.has('archive') || CURRENT_WINDOW.label.startsWith('archive');
const INITIAL_ARCHIVE = URL_PARAMS.get('archive');
const INITIAL_SOURCES = URL_PARAMS.getAll('sources');
const INITIAL_FORMAT = URL_PARAMS.get('format');
const INITIAL_EXTRACT = URL_PARAMS.get('extract') === '1';

const DEFAULT_PREFS: Prefs = {
  defaultFormat: 'zip',
  defaultLevel: 5,
  defaultPolicy: 'rename',
  openAfterExtract: false,
  confirmDelete: true,
  showHiddenFiles: true,
  theme: 'system',
};

interface StagedSource {
  path: string;
  name: string;
  isDir: boolean;
  size: number;
  exists: boolean;
}

interface JobState {
  id: string;
  kind: 'extract' | 'compress' | 'test' | 'add';
  update: ProgressUpdate;
  modal: ModalHandle | null;
  timer: number | null;
  done: boolean;
  extractReq?: ExtractRequest;
}

interface AppState {
  formats: FormatInfo[];
  appInfo: AppInfo | null;
  library: Library;
  listing: ArchiveListing | null;
  archivePassword: string | null;
  currentDir: string;
  history: string[];
  selection: Set<string>;
  anchorPath: string | null;
  search: string;
  sortKey: 'name' | 'size' | 'compressed' | 'modified';
  sortDir: 'asc' | 'desc';
  loading: boolean;
  job: JobState | null;
  dragHover: boolean;
  lastVisible: ArchiveEntryInfo[];
  expandedDirs: Set<string>;
}

const state: AppState = {
  formats: [],
  appInfo: null,
  library: { recents: [], favorites: [], prefs: { ...DEFAULT_PREFS } },
  listing: null,
  archivePassword: null,
  currentDir: '',
  history: [],
  selection: new Set(),
  anchorPath: null,
  search: '',
  sortKey: 'name',
  sortDir: 'asc',
  loading: false,
  job: null,
  dragHover: false,
  lastVisible: [],
  expandedDirs: new Set<string>(),
};

function $(id: string): HTMLElement {
  const node = document.getElementById(id);
  if (!node) throw new Error(`missing element #${id}`);
  return node;
}

function qs<T extends HTMLElement>(root: ParentNode, selector: string): T {
  const node = root.querySelector(selector);
  if (!node) throw new Error(`missing element ${selector}`);
  return node as T;
}

function esc(value: unknown): string {
  return String(value ?? '').replace(/[&<>"']/g, (c) => {
    switch (c) {
      case '&':
        return '&amp;';
      case '<':
        return '&lt;';
      case '>':
        return '&gt;';
      case '"':
        return '&quot;';
      default:
        return '&#39;';
    }
  });
}

function el(html: string): HTMLElement {
  const tpl = document.createElement('template');
  tpl.innerHTML = html.trim();
  return tpl.content.firstElementChild as HTMLElement;
}

function normalizePaths(result: string[] | string | null | undefined): string[] {
  if (!result) return [];
  return Array.isArray(result) ? result : [result];
}

function formatInfo(key: string): FormatInfo | undefined {
  return state.formats.find((f) => f.key === key);
}

function fmtBadge(format: string, label: string): { bg: string; fg: string; short: string } {
  return FORMAT_COLORS[format] ?? { bg: 'var(--fmt-badge-bg)', fg: 'var(--text-2)', short: (label || format || '?').replace('.', '').slice(0, 4).toUpperCase() };
}

function parentOfDir(path: string): string {
  const idx = path.lastIndexOf('/');
  return idx < 0 ? '' : path.slice(0, idx);
}

function stemForArchive(name: string): string {
  // For files remove the last extension; for directories keep the name.
  const idx = name.lastIndexOf('.');
  if (idx > 0) return name.slice(0, idx);
  return name;
}

function ensureUniqueDest(dest: string, formatKey: string): string {
  const info = formatInfo(formatKey);
  const ext = info?.extension ?? formatKey;
  const dir = dirname(dest);
  const base = basename(dest);
  const lower = base.toLowerCase();
  const proper = '.' + ext.toLowerCase();
  if (lower.endsWith(proper)) return dest;
  // Replace a known archive suffix if present; otherwise append.
  const stripped = stripArchiveExt(base);
  const hasKnownSuffix = stripped !== base;
  const newBase = hasKnownSuffix ? `${stripped}.${ext}` : `${base}.${ext}`;
  return joinPath(dir, newBase);
}

// ---------- Toasts ----------

function toast(message: string, type: 'success' | 'error' | 'info' = 'info', duration = 3000): void {
  const root = $('toast-root');
  const node = el(
    `<div class="toast ${type}">${icon(type === 'success' ? 'checkCircle' : type === 'error' ? 'alert' : 'info', 16)}<span>${esc(message)}</span></div>`,
  );
  root.appendChild(node);
  window.setTimeout(() => {
    node.classList.add('out');
    window.setTimeout(() => node.remove(), 220);
  }, duration);
}

async function copyText(text: string): Promise<void> {
  try {
    await navigator.clipboard.writeText(text);
    toast('已复制到剪贴板', 'success', 1600);
  } catch {
    const ta = document.createElement('textarea');
    ta.value = text;
    ta.style.position = 'fixed';
    ta.style.opacity = '0';
    document.body.appendChild(ta);
    ta.select();
    try {
      document.execCommand('copy');
      toast('已复制到剪贴板', 'success', 1600);
    } catch {
      toast('复制失败', 'error');
    }
    ta.remove();
  }
}

// ---------- Modal infrastructure ----------

interface ModalEntry {
  layer: HTMLElement;
  modal: HTMLElement;
  dismissible: boolean;
  close: () => void;
}

interface ModalHandle {
  layer: HTMLElement;
  modal: HTMLElement;
  close: (value?: any) => void;
  setDismissible: (value: boolean) => void;
}

interface ModalOptions {
  title?: string;
  subtitle?: string;
  icon?: string;
  iconTone?: '' | 'danger' | 'warn' | 'blue';
  width?: number;
  body?: string;
  footer?: string;
  dismissible?: boolean;
  bare?: boolean;
  bodyClass?: string;
  onMount?: (modal: HTMLElement, handle: ModalHandle) => void;
  onClose?: (value: any) => void;
}

const modalStack: ModalEntry[] = [];

function showModal(opts: ModalOptions): ModalHandle {
  const layer = document.createElement('div');
  layer.className = 'modal-layer';
  const modal = document.createElement('div');
  modal.className = 'modal';
  if (opts.width) modal.style.width = `${opts.width}px`;
  const dismissible = opts.dismissible !== false;
  if (opts.bare) {
    modal.innerHTML = opts.body ?? '';
  } else {
    modal.innerHTML = `
      <div class="modal-head">
        ${opts.icon ? `<div class="modal-head-icon ${opts.iconTone ?? ''}">${icon(opts.icon, 20)}</div>` : ''}
        <div class="modal-head-text">
          <h2 class="modal-title">${esc(opts.title ?? '')}</h2>
          ${opts.subtitle ? `<div class="modal-sub">${esc(opts.subtitle)}</div>` : ''}
        </div>
        ${dismissible ? `<button class="modal-close" data-modal-close title="关闭">${icon('close', 16)}</button>` : ''}
      </div>
      <div class="modal-body ${opts.bodyClass ?? ''}">${opts.body ?? ''}</div>
      ${opts.footer ? `<div class="modal-foot">${opts.footer}</div>` : ''}`;
  }
  layer.appendChild(modal);
  $('modal-root').appendChild(layer);
  hydrateIcons(modal);

  let closed = false;
  const entry: ModalEntry = { layer, modal, dismissible, close: () => closeModal() };
  const closeModal = (value?: any): void => {
    if (closed) return;
    closed = true;
    layer.classList.add('closing');
    layer.style.pointerEvents = 'none';
    const idx = modalStack.indexOf(entry);
    if (idx >= 0) modalStack.splice(idx, 1);
    window.setTimeout(() => {
      layer.remove();
      opts.onClose?.(value);
    }, 130);
  };
  modalStack.push(entry);

  layer.addEventListener('mousedown', (ev) => {
    if (ev.target === layer && entry.dismissible) closeModal();
  });
  modal.querySelectorAll('[data-modal-close]').forEach((btn) => {
    btn.addEventListener('click', () => {
      if (entry.dismissible) closeModal();
    });
  });

  const handle: ModalHandle = {
    layer,
    modal,
    close: (value?: any) => closeModal(value),
    setDismissible: (value: boolean) => {
      entry.dismissible = value;
    },
  };
  opts.onMount?.(modal, handle);
  const auto = modal.querySelector<HTMLElement>('[autofocus]');
  if (auto) window.setTimeout(() => auto.focus(), 30);
  return handle;
}

function closeAllModals(): void {
  for (const entry of [...modalStack].reverse()) {
    if (entry.dismissible) entry.close();
  }
}

document.addEventListener(
  'keydown',
  (ev) => {
    if (ev.key === 'Escape' && modalStack.length > 0) {
      const top = modalStack[modalStack.length - 1];
      if (top.dismissible) {
        ev.preventDefault();
        ev.stopPropagation();
        top.close();
      }
    }
  },
  true,
);

function showConfirm(opts: { title: string; message: string; confirmText?: string; tone?: 'danger' | 'normal'; icon?: string }): Promise<boolean> {
  return new Promise((resolve) => {
    const danger = opts.tone === 'danger';
    showModal({
      title: opts.title,
      icon: opts.icon ?? 'alert',
      iconTone: danger ? 'danger' : 'warn',
      width: 430,
      dismissible: true,
      body: `<div style="font-size:13px;line-height:1.65;color:var(--text-2);user-select:text">${esc(opts.message)}</div>`,
      footer: `<button class="btn btn-secondary" data-act="cancel">取消</button><button class="btn ${danger ? 'btn-danger' : 'btn-primary'}" data-act="ok">${esc(opts.confirmText ?? '确定')}</button>`,
      onMount: (modal, handle) => {
        qs<HTMLElement>(modal, '[data-act="cancel"]').addEventListener('click', () => handle.close(false));
        const ok = qs<HTMLElement>(modal, '[data-act="ok"]');
        ok.addEventListener('click', () => handle.close(true));
        window.setTimeout(() => ok.focus(), 60);
      },
      onClose: (v) => resolve(v === true),
    });
  });
}

function askPassword(opts: { archiveName?: string; message?: string; error?: string; title?: string } = {}): Promise<string | null> {
  return new Promise((resolve) => {
    const body = `
      <div class="pw-prompt">
        <div class="pw-prompt-ico">${icon('key', 26)}</div>
        <h2>${esc(opts.title ?? '需要密码')}</h2>
        <p>${esc(opts.message ?? (opts.archiveName ? `「${opts.archiveName}」已加密，请输入密码以继续。` : '此压缩包已加密，请输入密码以继续。'))}</p>
        <div class="input-row">
          <div class="input-icon-wrap">
            <input class="input" id="pw-input" type="password" placeholder="输入密码" autocomplete="off" spellcheck="false" autofocus />
            <button class="input-eye" id="pw-eye" type="button" title="显示密码">${icon('eye', 16)}</button>
          </div>
        </div>
        <div class="field-hint error" id="pw-error">${esc(opts.error ?? '')}</div>
        <div class="pw-actions">
          <button class="btn btn-secondary" id="pw-cancel" type="button">取消</button>
          <button class="btn btn-primary" id="pw-ok" type="button">${icon('lock', 15)}<span>解锁</span></button>
        </div>
      </div>`;
    showModal({
      bare: true,
      body,
      width: 400,
      dismissible: true,
      onMount: (modal, handle) => {
        const input = qs<HTMLInputElement>(modal, '#pw-input');
        const eye = qs<HTMLButtonElement>(modal, '#pw-eye');
        const err = qs<HTMLElement>(modal, '#pw-error');
        const submit = (): void => {
          const value = input.value;
          if (!value) {
            err.textContent = '请输入密码';
            input.classList.add('error');
            input.focus();
            return;
          }
          handle.close(value);
        };
        input.addEventListener('keydown', (ev) => {
          if (ev.key === 'Enter') {
            ev.preventDefault();
            submit();
          }
        });
        input.addEventListener('input', () => {
          input.classList.remove('error');
          if (err.textContent === '请输入密码') err.textContent = '';
        });
        eye.addEventListener('click', () => {
          const show = input.type === 'password';
          input.type = show ? 'text' : 'password';
          eye.innerHTML = icon(show ? 'eyeOff' : 'eye', 16);
        });
        qs<HTMLElement>(modal, '#pw-ok').addEventListener('click', submit);
        qs<HTMLElement>(modal, '#pw-cancel').addEventListener('click', () => handle.close(null));
        window.setTimeout(() => input.focus(), 50);
      },
      onClose: (v) => resolve(typeof v === 'string' ? v : null),
    });
  });
}

// ---------- Library, theme & sidebar ----------

let saveTimer: number | null = null;

function persistLibrary(immediate = false): void {
  if (saveTimer !== null) {
    window.clearTimeout(saveTimer);
    saveTimer = null;
  }
  const run = (): void => {
    api.saveLibrary(state.library).catch(() => {});
  };
  if (immediate) run();
  else saveTimer = window.setTimeout(run, 280);
}

function applyTheme(): void {
  const theme = state.library.prefs.theme;
  if (theme === 'light' || theme === 'dark') {
    document.documentElement.dataset.theme = theme;
  } else {
    delete document.documentElement.dataset.theme;
  }
}

function itemFromListing(l: ArchiveListing, now: number): RecentItem {
  return {
    path: l.path,
    name: l.name,
    format: l.format,
    formatLabel: l.formatLabel,
    size: l.totalSize,
    archiveSize: l.archiveSize,
    addedAt: now,
    lastOpenedAt: now,
  };
}

function recordRecent(l: ArchiveListing): void {
  const now = Date.now();
  const list = state.library.recents.filter((r) => r.path !== l.path);
  list.unshift(itemFromListing(l, now));
  state.library.recents = list.slice(0, 12);
  persistLibrary();
  renderSidebar();
}

function syncRecentWithListing(l: ArchiveListing): void {
  const existing = state.library.recents.find((r) => r.path === l.path);
  if (!existing) return;
  existing.name = l.name;
  existing.format = l.format;
  existing.formatLabel = l.formatLabel;
  existing.size = l.totalSize;
  existing.archiveSize = l.archiveSize;
  persistLibrary();
  renderSidebar();
}

function isFavorite(path: string): boolean {
  return state.library.favorites.some((f) => f.path === path);
}

function sideEntryHtml(item: RecentItem, kind: 'fav' | 'recent'): string {
  const badge = fmtBadge(item.format, item.formatLabel);
  const meta = [item.formatLabel, item.size ? fmtSize(item.size) : '', kind === 'recent' ? fmtRelative(item.lastOpenedAt) : '']
    .filter(Boolean)
    .join(' · ');
  const active = state.listing?.path === item.path ? 'active' : '';
  return `<button class="entry-item ${active}" data-side-action="open" data-kind="${kind}" data-path="${esc(item.path)}" title="${esc(item.path)}">
    <span class="entry-fmt" style="background:${badge.bg};color:${badge.fg}">${esc(badge.short)}</span>
    <span class="entry-text"><span class="entry-name">${esc(item.name)}</span><span class="entry-meta">${esc(meta)}</span></span>
    <span class="entry-remove" data-side-action="remove" data-kind="${kind}" data-path="${esc(item.path)}" title="移除" role="button">${icon('close', 13)}</span>
  </button>`;
}

function renderSidebar(): void {
  const favList = $('fav-list');
  const recentList = $('recent-list');
  const favs = state.library.favorites;
  const recents = state.library.recents;
  $('fav-count').textContent = favs.length ? String(favs.length) : '';
  favList.innerHTML = favs.length
    ? favs.map((f) => sideEntryHtml(f, 'fav')).join('')
    : `<div class="side-empty">打开压缩包后，点击标题旁的星标即可收藏。</div>`;
  recentList.innerHTML = recents.length
    ? recents.map((r) => sideEntryHtml(r, 'recent')).join('')
    : `<div class="side-empty">最近打开的压缩包会出现在这里。</div>`;
  $('nav-home').classList.toggle('active', !state.listing);
  $('recent-clear').style.visibility = recents.length ? 'visible' : 'hidden';
}

function handleSidebarListClick(ev: MouseEvent): void {
  const target = ev.target as HTMLElement;
  const remove = target.closest<HTMLElement>('[data-side-action="remove"]');
  if (remove) {
    ev.stopPropagation();
    const kind = remove.dataset.kind;
    const path = remove.dataset.path ?? '';
    if (kind === 'fav') {
      state.library.favorites = state.library.favorites.filter((f) => f.path !== path);
    } else {
      state.library.recents = state.library.recents.filter((r) => r.path !== path);
    }
    persistLibrary();
    renderSidebar();
    updateToolbar();
    return;
  }
  const open = target.closest<HTMLElement>('[data-side-action="open"]');
  if (!open) return;
  const path = open.dataset.path;
  if (path) void openArchive(path);
}

async function toggleFavorite(): Promise<void> {
  const l = state.listing;
  if (!l) return;
  let lib: Library;
  try {
    lib = await api.loadLibrary();
  } catch {
    lib = state.library;
  }
  state.library = {
    recents: Array.isArray(lib.recents) ? lib.recents : [],
    favorites: Array.isArray(lib.favorites) ? lib.favorites : [],
    prefs: { ...DEFAULT_PREFS, ...(lib.prefs ?? {}) },
  };
  let message = '';
  if (isFavorite(l.path)) {
    state.library.favorites = state.library.favorites.filter((f) => f.path !== l.path);
    message = '已取消收藏';
  } else {
    state.library.favorites.unshift(itemFromListing(l, Date.now()));
    state.library.favorites = state.library.favorites.slice(0, 30);
    message = '已收藏';
  }
  try {
    await api.saveLibrary(state.library);
  } catch {
    /* ignore */
  }
  updateToolbar();
  toast(message, 'success', 1500);
}

function updateArchLabel(): void {
  const arch = state.appInfo?.arch ?? 'aarch64';
  const label = arch === 'aarch64' ? 'Apple Silicon · ARM64' : `${arch} 原生`;
  $('arch-label').textContent = label;
}

// ---------- Rendering: home shell + compact archive window ----------

function parentRowHtml(): string {
  return `<div class="row parent-row" data-parent="1" role="option" title="返回上一级文件夹">
    <div class="cell name"><span class="file-ico folder">${icon('folder', 16)}</span><span class="nm">..</span></div>
    <div class="cell right dim">—</div>
    <div class="cell right dim">—</div>
    <div class="cell right dim">—</div>
    <div class="cell dim">—</div>
    <div class="cell dim c-method">—</div>
  </div>`;
}

function renderArchiveChrome(): void {
  const l = state.listing;
  if (!l) return;
  const badge = fmtBadge(l.format, l.formatLabel);
  const badgeEl = $('ac-title-badge');
  badgeEl.textContent = badge.short;
  badgeEl.style.background = badge.bg;
  badgeEl.style.color = badge.fg;
  const nameEl = $('ac-title-name');
  nameEl.textContent = l.name;
  nameEl.title = l.path;
  const lockEl = $('ac-title-lock');
  lockEl.hidden = !l.encrypted;
  lockEl.innerHTML = l.encrypted ? icon('lock', 15) : '';
  if (l.encrypted) (lockEl.firstElementChild as HTMLElement | null)?.style.setProperty('color', '#E0A020');
  const metaParts: string[] = [];
  if (l.isSplit) metaParts.push(`分卷 ${l.volumes.length}`);
  if (l.comment) metaParts.push('含注释');
  $('ac-title-stat').textContent = metaParts.join(' · ');

  const favBtn = $('ac-title-fav') as HTMLButtonElement;
  const on = isFavorite(l.path);
  favBtn.classList.toggle('on', on);
  favBtn.innerHTML = icon(on ? 'starFill' : 'star', 17);
  (favBtn.firstElementChild as HTMLElement | null)?.style.setProperty('color', on ? '#F5B301' : '#C9C9D0');
  favBtn.title = on ? '取消收藏' : '收藏此压缩包';

  const acSearch = $('ac-search-input') as HTMLInputElement;
  acSearch.disabled = state.loading;
  if (acSearch.value !== state.search) acSearch.value = state.search;
  $('ac-search-clear').hidden = state.search.length === 0;
}

function expandAncestors(dir: string): void {
  state.expandedDirs.add('');
  if (!dir) return;
  let acc = '';
  for (const part of dir.split('/')) {
    acc = acc ? `${acc}/${part}` : part;
    state.expandedDirs.add(acc);
  }
}

function renderTree(): void {
  const l = state.listing;
  const tree = $('ac-tree');
  if (!l) {
    tree.innerHTML = '';
    return;
  }
  const showHidden = state.library.prefs.showHiddenFiles;
  const children = new Map<string, ArchiveEntryInfo[]>();
  for (const e of l.entries) {
    if (!e.isDir) continue;
    if (!showHidden && e.name.startsWith('.')) continue;
    const arr = children.get(e.parent) ?? [];
    arr.push(e);
    children.set(e.parent, arr);
  }
  for (const arr of children.values()) {
    arr.sort((a, b) => a.name.localeCompare(b.name, 'zh-CN', { numeric: true, sensitivity: 'base' }));
  }
  state.expandedDirs.add('');
  const rowHtml = (dir: string, depth: number, kids: ArchiveEntryInfo[]): string => {
    const hasKids = kids.length > 0;
    const expanded = state.expandedDirs.has(dir);
    const active = state.currentDir === dir;
    const label = depth === 0 ? l.name : dir.slice(dir.lastIndexOf('/') + 1);
    let html = `<div class="tree-row ${active ? 'active' : ''}" data-tree-dir="${esc(dir)}" style="padding-left:${8 + depth * 16}px" title="${esc(dir || l.path)}" role="treeitem" aria-expanded="${hasKids ? expanded : ''}">
      <button class="tree-caret ${hasKids ? '' : 'empty'}" data-tree-toggle="${esc(dir)}" type="button" tabindex="-1" aria-label="展开或折叠">${hasKids ? icon(expanded ? 'chevronDown' : 'chevronRight', 13) : ''}</button>
      <span class="tree-ico">${icon(depth === 0 ? 'archive' : 'folder', depth === 0 ? 15 : 16)}</span>
      <span class="tree-label">${esc(label)}</span>
    </div>`;
    if (hasKids && expanded) {
      for (const child of children.get(dir) ?? []) {
        html += rowHtml(child.path, depth + 1, children.get(child.path) ?? []);
      }
    }
    return html;
  };
  tree.innerHTML = rowHtml('', 0, children.get('') ?? []);
  const activeEl = tree.querySelector<HTMLElement>('.tree-row.active');
  activeEl?.scrollIntoView({ block: 'nearest' });
}

function renderCrumbs(): void {
  const bar = $('ac-crumbs');
  const l = state.listing;
  if (!l) {
    bar.innerHTML = '';
    return;
  }
  const parts = state.currentDir ? state.currentDir.split('/') : [];
  let html = `<button class="ac-crumb root ${parts.length === 0 ? 'current' : ''}" data-crumb="" type="button" title="${esc(l.path)}"><span>${icon('archive', 13)}</span><span>${esc(l.name)}</span></button>`;
  let acc = '';
  parts.forEach((part, i) => {
    acc = acc ? `${acc}/${part}` : part;
    html += `<span class="ac-crumb-sep">${icon('chevronRight', 12)}</span><button class="ac-crumb ${i === parts.length - 1 ? 'current' : ''}" data-crumb="${esc(acc)}" type="button" title="${esc(acc)}"><span>${esc(part)}</span></button>`;
  });
  bar.innerHTML = html;
}

const COLUMNS: { key: 'name' | 'size' | 'compressed' | 'ratio' | 'modified' | 'method'; label: string; right?: boolean; cls?: string; sortable?: boolean }[] = [
  { key: 'name', label: '名称', sortable: true },
  { key: 'size', label: '大小', right: true, sortable: true },
  { key: 'compressed', label: '压缩后', right: true, sortable: true },
  { key: 'ratio', label: '压缩比', right: true, sortable: false },
  { key: 'modified', label: '修改时间', sortable: true },
  { key: 'method', label: '算法', cls: 'c-method', sortable: false },
];

function renderTableHead(): void {
  const head = $('ac-table-head');
  const l = state.listing;
  if (!l) {
    head.innerHTML = '';
    return;
  }
  head.innerHTML = COLUMNS.map((c) => {
    const isActive = c.sortable && state.sortKey === c.key;
    const cls = ['th', c.right ? 'right' : '', c.sortable ? 'sortable' : '', isActive ? 'active' : '', c.cls ?? ''].filter(Boolean).join(' ');
    const arrow = isActive ? `<span class="sort-ico">${icon(state.sortDir === 'asc' ? 'chevronUp' : 'chevronDown', 12)}</span>` : '';
    return `<div class="${cls}" ${c.sortable ? `data-sort="${c.key}" title="按${c.label}排序"` : ''}>${esc(c.label)}${arrow}</div>`;
  }).join('');
}

function currentDirEntries(): ArchiveEntryInfo[] {
  const l = state.listing;
  if (!l) return [];
  return l.entries.filter((e) => e.parent === state.currentDir);
}

function l_compressedKnown(): boolean {
  return state.listing?.compressedKnown ?? false;
}

function filterAndSort(entries: ArchiveEntryInfo[], forDisplay: boolean): ArchiveEntryInfo[] {
  const q = forDisplay ? state.search.trim().toLowerCase() : '';
  const showHidden = state.library.prefs.showHiddenFiles;
  const filtered = entries.filter((e) => {
    if (forDisplay && !showHidden && e.name.startsWith('.')) return false;
    if (q && !(e.name.toLowerCase().includes(q) || e.path.toLowerCase().includes(q))) return false;
    return true;
  });
  const dir = state.sortDir === 'asc' ? 1 : -1;
  const key = state.sortKey;
  return [...filtered].sort((a, b) => {
    if (a.isDir !== b.isDir) return a.isDir ? -1 : 1;
    let cmp = 0;
    if (key === 'name') {
      cmp = a.name.localeCompare(b.name, 'zh-CN', { numeric: true, sensitivity: 'base' });
    } else if (key === 'size') {
      cmp = (a.sizeKnown ? a.size : -1) - (b.sizeKnown ? b.size : -1);
    } else if (key === 'compressed') {
      const ar = a.isDir || !l_compressedKnown() ? -1 : a.compressedSize;
      const br = b.isDir || !l_compressedKnown() ? -1 : b.compressedSize;
      cmp = ar - br;
    } else if (key === 'modified') {
      cmp = (a.modifiedMs ?? 0) - (b.modifiedMs ?? 0);
    }
    if (cmp === 0) cmp = a.name.localeCompare(b.name, 'zh-CN', { numeric: true, sensitivity: 'base' });
    return cmp * dir;
  });
}

function rowHtml(e: ArchiveEntryInfo): string {
  const l = state.listing!;
  const spec = fileIconSpec(e.name, e.isDir);
  const selected = state.selection.has(e.path);
  const sizeKnown = !e.isDir && e.sizeKnown;
  const sizeCell = e.isDir ? '—' : sizeKnown ? fmtSize(e.size) : '—';
  const packedCell = e.isDir ? '—' : l.compressedKnown ? fmtSize(e.compressedSize) : '—';
  const ratioCell = !e.isDir && sizeKnown && e.size > 0 && l.compressedKnown && e.compressedSize > 0 ? fmtPercent(e.compressedSize / e.size) : '—';
  const methodCell = e.isDir
    ? ''
    : e.encrypted
      ? `<span class="enc-lock" title="已加密">${icon('lock', 12)}<span>${esc(e.method ?? 'AES')}</span></span>`
      : esc(e.method ?? '—');
  return `<div class="row ${selected ? 'selected' : ''}" data-path="${esc(e.path)}" data-dir="${e.isDir ? '1' : '0'}" role="option" aria-selected="${selected}">
    <div class="cell name" title="${esc(e.name)}"><span class="file-ico ${e.isDir ? 'folder' : ''}" style="background:${spec.bg};color:${spec.color}">${icon(spec.icon, 16)}</span><span class="nm">${esc(e.name)}</span></div>
    <div class="cell right ${sizeCell === '—' ? 'dim' : ''}">${sizeCell}</div>
    <div class="cell right ${packedCell === '—' ? 'dim' : ''}">${packedCell}</div>
    <div class="cell right ${ratioCell === '—' ? 'dim' : ''}">${ratioCell}</div>
    <div class="cell dim">${fmtDate(e.modifiedMs)}</div>
    <div class="cell dim c-method">${methodCell}</div>
  </div>`;
}

function renderFileList(): void {
  const body = $('ac-file-list');
  const l = state.listing;
  if (!l) {
    state.lastVisible = [];
    body.innerHTML = `<div class="table-empty"><div class="te-ico">${icon('archive', 24)}</div><div>还没有打开压缩包<br>点击工具栏的「打开」选择一个压缩包</div></div>`;
    return;
  }
  const all = currentDirEntries();
  const list = filterAndSort(all, true);
  state.lastVisible = list;
  const searching = state.search.trim().length > 0;
  $('ac-view-note').textContent = searching ? `找到 ${list.length} 项` : `本文件夹 ${list.length} 项`;
  const withParent = !!state.currentDir && !searching;
  if (list.length === 0) {
    const iconName = searching ? 'search' : state.currentDir ? 'folderOpen' : 'archive';
    const text = searching
      ? `没有找到包含「${state.search.trim()}」的项目`
      : state.currentDir
        ? '此文件夹为空'
        : '这个压缩包里还没有文件';
    body.innerHTML = `${withParent ? parentRowHtml() : ''}<div class="table-empty"><div class="te-ico">${icon(iconName, 24)}</div><div>${esc(text)}</div></div>`;
    body.scrollTop = 0;
    return;
  }
  const scrollTop = body.scrollTop;
  body.innerHTML = `${withParent ? parentRowHtml() : ''}${list.map((e) => rowHtml(e)).join('')}`;
  body.scrollTop = scrollTop;
}

function selectedEntries(): ArchiveEntryInfo[] {
  const l = state.listing;
  if (!l) return [];
  return l.entries.filter((e) => state.selection.has(e.path));
}

function renderStatus(): void {
  const left = $('ac-status-left');
  const right = $('ac-status-right');
  const l = state.listing;
  if (!l) {
    left.textContent = '未打开压缩包';
    left.title = '';
    right.innerHTML = '';
    right.title = '';
    return;
  }
  const sel = selectedEntries();
  const selFiles = sel.filter((e) => !e.isDir);
  const selSize = selFiles.reduce((acc, e) => acc + (e.sizeKnown ? e.size : 0), 0);
  if (sel.length > 0) {
    left.textContent = `已选择 ${sel.length} 项${selFiles.length ? ` · ${fmtSize(selSize)}` : ''}`;
    left.title = left.textContent;
  } else if (l.comment) {
    left.textContent = `注释：${l.comment}`;
    left.title = l.comment;
  } else {
    left.textContent = '双击打开 · 空格预览 · 拖到访达可导出';
    left.title = '';
  }
  const unknownSize = l.entries.some((e) => !e.isDir && !e.sizeKnown);
  const sav = savingsText(l.ratio);
  const parts = [
    `<span>文件: <span class="ac-status-strong">${l.totalFiles}</span></span>`,
    `<span>文件夹: <span class="ac-status-strong">${l.totalDirs}</span></span>`,
    `<span class="ac-hide-narrow">解压后: <span class="ac-status-strong">${unknownSize ? '—' : fmtSize(l.totalSize)}</span></span>`,
    `<span>压缩后: <span class="ac-status-strong">${fmtSize(l.totalCompressed)}</span></span>`,
    sav.kind === 'neutral' ? '' : `<span class="ac-saving ${sav.kind}">${esc(sav.text)}</span>`,
  ].filter(Boolean);
  right.innerHTML = `<span class="ac-status-ico">${icon('archive', 15)}</span>${parts.join('<span class="ac-status-sep">·</span>')}`;
  const iconEl = right.querySelector<HTMLElement>('.ac-status-ico');
  if (iconEl) iconEl.style.color = '#7C5CFF';
  right.title = `解压后大小 ${unknownSize ? '—' : fmtSize(l.totalSize)}，压缩后 ${fmtSize(l.totalCompressed)}`;
}

function updateToolbar(): void {
  const l = state.listing;
  const busy = state.loading || !!state.job;
  const ids = ['actb-open', 'actb-extract', 'actb-extract-menu', 'actb-new', 'actb-add', 'actb-delete', 'actb-test', 'actb-preview', 'actb-more', 'actb-reveal', 'actb-close', 'ac-title-fav'] as const;
  if (!l) {
    for (const id of ids) {
      const node = document.getElementById(id) as HTMLButtonElement | null;
      if (node) node.disabled = true;
    }
    return;
  }
  const n = state.selection.size;
  const sel = selectedEntries();
  const plainZip = l.format === 'zip' && !l.isSplit;
  const extractLabel = document.getElementById('actb-extract-label');
  if (extractLabel) extractLabel.textContent = n > 0 ? `解压 (${n})` : '解压';
  const actExtract = $('actb-extract') as HTMLButtonElement;
  actExtract.title = n > 0 ? `智能解压选中的 ${n} 项（⌘E）` : '智能解压（⌘E）';
  actExtract.disabled = busy;
  ($('actb-extract-menu') as HTMLButtonElement).disabled = busy;
  ($('actb-open') as HTMLButtonElement).disabled = busy;
  ($('actb-new') as HTMLButtonElement).disabled = busy;
  const addBtn = $('actb-add') as HTMLButtonElement;
  addBtn.disabled = busy || !plainZip;
  addBtn.title = plainZip ? '向当前 ZIP 添加文件' : '仅普通 ZIP 支持直接添加文件';
  const delBtn = $('actb-delete') as HTMLButtonElement;
  delBtn.disabled = busy || !plainZip || n === 0;
  delBtn.title = !plainZip ? '仅普通 ZIP 支持直接删除条目' : n === 0 ? '请先选择要删除的条目' : `删除选中的 ${n} 项（Backspace）`;
  ($('actb-test') as HTMLButtonElement).disabled = busy;
  const prevBtn = $('actb-preview') as HTMLButtonElement;
  prevBtn.disabled = busy || sel.length !== 1 || sel[0].isDir;
  prevBtn.title = sel.length === 1 && !sel[0].isDir ? `预览「${sel[0].name}」（空格）` : '请选择一个文件后预览（空格）';
  ($('actb-more') as HTMLButtonElement).disabled = busy;
  ($('actb-reveal') as HTMLButtonElement).disabled = busy;
  ($('actb-close') as HTMLButtonElement).disabled = !!state.job;
  const titleFav = $('ac-title-fav') as HTMLButtonElement;
  const titleFavOn = isFavorite(l.path);
  titleFav.classList.toggle('on', titleFavOn);
  titleFav.innerHTML = icon(titleFavOn ? 'starFill' : 'star', 17);
  (titleFav.firstElementChild as HTMLElement | null)?.style.setProperty('color', titleFavOn ? '#F5B301' : '#C9C9D0');
  titleFav.title = titleFavOn ? '取消收藏' : '收藏此压缩包';
  titleFav.disabled = busy;
}

function renderAll(): void {
  const shell = $('archive-shell');
  if (!ARCHIVE_WINDOW) {
    shell.hidden = true;
    return;
  }
  shell.hidden = false;
  $('ac-loading-veil').hidden = !state.loading;
  const has = !!state.listing;
  if (has) {
    renderArchiveChrome();
    renderTree();
    renderCrumbs();
    renderTableHead();
    renderFileList();
  } else {
    $('ac-tree').innerHTML = '';
    $('ac-crumbs').innerHTML = '';
    $('ac-view-note').textContent = '';
    $('ac-table-head').innerHTML = '';
    state.lastVisible = [];
    renderFileList();
    const titleName = $('ac-title-name');
    titleName.textContent = '轻zip';
    titleName.title = '';
    $('ac-title-badge').textContent = 'qzip';
    $('ac-title-badge').style.background = '#EAE8FE';
    $('ac-title-badge').style.color = '#5B4BD6';
    $('ac-title-lock').hidden = true;
    $('ac-title-stat').textContent = '';
  }
  updateToolbar();
  renderStatus();
  document.title = has && state.listing ? `${state.listing.name} - 轻zip` : '轻zip';
}

// ---------- Selection & navigation ----------

function applySelectionClasses(): void {
  document.querySelectorAll<HTMLElement>('#ac-file-list .row[data-path]').forEach((row) => {
    const on = state.selection.has(row.dataset.path ?? '');
    row.classList.toggle('selected', on);
    row.setAttribute('aria-selected', String(on));
  });
}

function updateSelectionUI(): void {
  applySelectionClasses();
  updateToolbar();
  renderStatus();
}

function selectAllVisible(): void {
  state.selection = new Set(state.lastVisible.map((e) => e.path));
  state.anchorPath = state.lastVisible[0]?.path ?? null;
  updateSelectionUI();
}

function goToDir(dir: string, pushHistory = true): void {
  if (!state.listing) return;
  if (pushHistory && dir !== state.currentDir) state.history.push(state.currentDir);
  state.currentDir = dir;
  state.selection.clear();
  state.anchorPath = null;
  state.search = '';
  expandAncestors(dir);
  closeContextMenu();
  renderAll();
  $('ac-file-list').scrollTop = 0;
}

function goBack(): void {
  if (!state.listing || state.history.length === 0) return;
  const prev = state.history.pop();
  state.currentDir = prev ?? '';
  state.selection.clear();
  state.anchorPath = null;
  state.search = '';
  expandAncestors(state.currentDir);
  closeContextMenu();
  renderAll();
  $('ac-file-list').scrollTop = 0;
}

function goUp(): void {
  if (!state.listing || !state.currentDir) return;
  goToDir(parentOfDir(state.currentDir));
}

function closeArchive(): void {
  closeContextMenu();
  state.listing = null;
  state.archivePassword = null;
  state.currentDir = '';
  state.history = [];
  state.expandedDirs = new Set();
  state.selection.clear();
  state.anchorPath = null;
  state.search = '';
  state.lastVisible = [];
  renderAll();
}

function ensureCurrentDirValid(): void {
  const l = state.listing;
  if (!l) return;
  const exists = (dir: string): boolean =>
    dir === '' || l.entries.some((e) => e.path === dir || e.path.startsWith(dir + '/'));
  let dir = state.currentDir;
  while (dir && !exists(dir)) dir = parentOfDir(dir);
  state.currentDir = dir;
  state.history = state.history.filter((h) => exists(h));
  const dirs = new Set(l.entries.filter((e) => e.isDir).map((e) => e.path));
  state.expandedDirs = new Set([...state.expandedDirs].filter((d) => d === '' || dirs.has(d)));
  expandAncestors(state.currentDir);
  const paths = new Set(l.entries.map((e) => e.path));
  state.selection = new Set([...state.selection].filter((p) => paths.has(p)));
  if (state.anchorPath && !paths.has(state.anchorPath)) state.anchorPath = null;
}

function pruneSelectionToVisible(): void {
  const paths = new Set(state.lastVisible.map((e) => e.path));
  state.selection = new Set([...state.selection].filter((p) => paths.has(p)));
  if (state.anchorPath && !paths.has(state.anchorPath)) state.anchorPath = null;
}

// ---------- Context menus & popover menus ----------

interface MenuEntry {
  label: string;
  icon?: string;
  action?: () => void;
  danger?: boolean;
  disabled?: boolean;
  kbd?: string;
}

type MenuItem = MenuEntry | 'sep';

function closeContextMenu(): void {
  const menu = $('context-menu');
  if ((menu as HTMLElement).hidden) return;
  menu.hidden = true;
  menu.innerHTML = '';
}

function showContextMenu(x: number, y: number, items: MenuItem[]): void {
  const menu = $('context-menu');
  menu.innerHTML = items
    .map((item, i) => {
      if (item === 'sep') return '<div class="menu-sep"></div>';
      return `<button class="menu-item ${item.danger ? 'danger' : ''}" data-mi="${i}" ${item.disabled ? 'disabled' : ''} type="button">
        ${item.icon ? icon(item.icon, 16) : '<span style="width:16px;flex:none"></span>'}
        <span>${esc(item.label)}</span>
        ${item.kbd ? `<span class="menu-kbd">${esc(item.kbd)}</span>` : ''}
      </button>`;
    })
    .join('');
  menu.hidden = false;
  menu.style.left = '0px';
  menu.style.top = '0px';
  const rect = menu.getBoundingClientRect();
  const left = Math.max(8, Math.min(x, window.innerWidth - rect.width - 8));
  const top = Math.max(8, Math.min(y, window.innerHeight - rect.height - 8));
  menu.style.left = `${left}px`;
  menu.style.top = `${top}px`;
  menu.querySelectorAll<HTMLElement>('[data-mi]').forEach((btn) => {
    btn.addEventListener('click', () => {
      const entry = items[Number(btn.dataset.mi)];
      closeContextMenu();
      if (entry && entry !== 'sep') entry.action?.();
    });
  });
}

function showEntryMenu(x: number, y: number, entry: ArchiveEntryInfo): void {
  const l = state.listing;
  if (!l) return;
  const n = state.selection.size;
  const sel = selectedEntries();
  const canDelete = l.format === 'zip' && !l.isSplit;
  const items: MenuItem[] = [];
  if (entry.isDir) {
    items.push({ label: '打开文件夹', icon: 'folderOpen', kbd: '↩', action: () => goToDir(entry.path) });
  } else {
    items.push({ label: '预览', icon: 'eye', kbd: 'Space', action: () => void previewEntry(entry.path) });
  }
  items.push({
    label: n > 1 ? `解压选中项 (${n})` : '解压此项',
    icon: 'extract',
    action: () => void quickExtract(),
  });
  if (entry.isDir && n === 1) {
    items.push({ label: '仅解压此文件夹…', icon: 'folderOpen', action: () => openExtractDialog({ scope: 'selected', dest: defaultExtractDestForSelection() }) });
  }
  items.push('sep');
  items.push({ label: '复制名称', icon: 'copy', action: () => void copyText(entry.name) });
  items.push({ label: '复制完整路径', icon: 'copy', action: () => void copyText(entry.path) });
  items.push('sep');
  items.push({ label: `从压缩包中删除${sel.length > 1 ? ` (${sel.length})` : ''}`, icon: 'trash', danger: true, disabled: !canDelete, action: () => void deleteSelected() });
  items.push({ label: '压缩包信息', icon: 'info', action: () => showInfoDialog() });
  showContextMenu(x, y, items);
}

function showBlankMenu(x: number, y: number): void {
  const l = state.listing;
  if (!l) return;
  showContextMenu(x, y, [
    { label: '全选', icon: 'checkCircle', kbd: '⌘A', action: () => selectAllVisible() },
    { label: '刷新列表', icon: 'refresh', action: () => void refreshArchive() },
    'sep',
    { label: '解压到指定文件夹…', icon: 'extract', action: () => openExtractDialog({ scope: state.selection.size ? 'selected' : 'all' }) },
    { label: '测试压缩包', icon: 'shield', action: () => void runTest() },
    { label: '压缩包信息', icon: 'info', action: () => showInfoDialog() },
    'sep',
    { label: '在访达中显示压缩包', icon: 'folderOpen', action: () => void revealArchive() },
    { label: '关闭压缩包', icon: 'close', action: () => void closeCurrentWindow() },
  ]);
}

function openMoreMenu(): void {
  const l = state.listing;
  if (!l) return;
  const anchor = document.getElementById(l ? 'actb-more' : 'btn-more') ?? $('btn-more');
  const rect = anchor.getBoundingClientRect();
  const n = state.selection.size;
  showContextMenu(rect.left, rect.bottom + 6, [
    { label: n ? `解压到指定文件夹（选中 ${n} 项）…` : '解压到指定文件夹…', icon: 'extract', action: () => openExtractDialog({ scope: n ? 'selected' : 'all' }) },
    { label: '测试压缩包', icon: 'shield', action: () => void runTest() },
    { label: '压缩包信息', icon: 'info', action: () => showInfoDialog() },
    'sep',
    { label: '从压缩包中删除选中项', icon: 'trash', danger: true, disabled: n === 0 || l.format !== 'zip' || l.isSplit, action: () => void deleteSelected() },
    { label: '在访达中显示', icon: 'folderOpen', action: () => void revealArchive() },
    { label: '设置…', icon: 'settings', action: () => void openSettingsWindowFromMenu() },
    'sep',
    { label: '关闭压缩包', icon: 'close', action: () => void closeCurrentWindow() },
  ]);
}

function openCaretMenu(): void {
  const l = state.listing;
  if (!l) return;
  const anchor = document.getElementById('actb-extract-menu') ?? $('actb-extract-menu');
  const rect = anchor.getBoundingClientRect();
  const n = state.selection.size;
  showContextMenu(rect.left - 110, rect.bottom + 6, [
    { label: n ? `解压选中项 (${n}) 到指定文件夹…` : '解压到指定文件夹…', icon: 'extract', action: () => openExtractDialog({ scope: n ? 'selected' : 'all' }) },
    { label: '仅解压选中项…', icon: 'folderOpen', disabled: n === 0, action: () => openExtractDialog({ scope: 'selected' }) },
    'sep',
    { label: '测试压缩包', icon: 'shield', action: () => void runTest() },
    { label: '压缩包信息', icon: 'info', action: () => showInfoDialog() },
  ]);
}

document.addEventListener(
  'mousedown',
  (ev) => {
    const menu = $('context-menu');
    if (menu.hidden) return;
    if (menu.contains(ev.target as Node)) return;
    closeContextMenu();
  },
  true,
);
document.addEventListener('scroll', () => closeContextMenu(), true);
window.addEventListener('blur', () => closeContextMenu());
window.addEventListener('resize', () => closeContextMenu());

// ---------- Opening archives, pickers, drag & drop ----------

function looksLikeArchiveName(name: string): boolean {
  return /\.(zip|zipx|jar|7z|rar|tar|tgz|tbz2|tbz|txz|tzst|gz|bz2|xz|zst|zstd|001)$/i.test(name);
}

async function rememberRecent(l: ArchiveListing): Promise<void> {
  try {
    const lib = await api.loadLibrary();
    const now = Date.now();
    const list = (lib.recents ?? []).filter((r) => r.path !== l.path);
    list.unshift(itemFromListing(l, now));
    await api.saveLibrary({
      recents: list.slice(0, 12),
      favorites: lib.favorites ?? [],
      prefs: { ...DEFAULT_PREFS, ...(lib.prefs ?? {}) },
    });
  } catch {
    /* non-critical */
  }
}

async function openArchive(path: string, opts: { password?: string | null } = {}): Promise<void> {
  if (state.job) {
    toast('请等待当前任务完成', 'info');
    return;
  }
  if (state.loading) return;
  closeContextMenu();
  state.loading = true;
  renderAll();
  let pw: string | null = opts.password ?? null;
  let hadBadAttempt = false;
  try {
    for (let attempt = 0; attempt < 8; attempt++) {
      try {
        const listing = await api.listArchive(path, pw);
        state.listing = listing;
        state.archivePassword = pw;
        state.currentDir = '';
        state.history = [];
        state.expandedDirs = new Set(['']);
        state.selection = new Set();
        state.anchorPath = null;
        state.search = '';
        state.lastVisible = [];
        state.loading = false;
        renderAll();
        void rememberRecent(listing);
        if (listing.warnings.length > 0) {
          toast(listing.warnings.join('；'), 'info', 4200);
        }
        return;
      } catch (e) {
        const code = errCode(e);
        if (code === 'NEED_PASSWORD' || code === 'BAD_PASSWORD') {
          const p = await askPassword({
            archiveName: basename(path),
            error: hadBadAttempt || code === 'BAD_PASSWORD' ? '密码不正确，请重试' : undefined,
          });
          if (p === null) break;
          pw = p;
          hadBadAttempt = code === 'BAD_PASSWORD';
          continue;
        }
        showErrorModal('无法打开压缩包', errMessage(e), code);
        break;
      }
    }
  } finally {
    state.loading = false;
    renderAll();
  }
}

async function pickAndOpenArchive(): Promise<void> {
  if (state.job) {
    toast('请等待当前任务完成', 'info');
    return;
  }
  if (state.loading) return;
  try {
    const res = await openDialog({
      multiple: false,
      title: '打开压缩包',
      filters: [
        { name: '压缩包', extensions: ['zip', 'zipx', 'jar', '7z', 'rar', 'tar', 'gz', 'tgz', 'bz2', 'tbz2', 'xz', 'txz', 'zst', 'tzst', '001'] },
        { name: '所有文件', extensions: ['*'] },
      ],
    });
    const paths = normalizePaths(res);
    if (paths.length > 0) await openArchive(paths[0]);
  } catch (e) {
    toast(`无法打开文件选择器：${errMessage(e)}`, 'error');
  }
}

async function refreshArchive(): Promise<void> {
  const l = state.listing;
  if (!l || state.loading || state.job) return;
  state.loading = true;
  renderAll();
  try {
    const fresh = await api.listArchive(l.path, state.archivePassword);
    state.listing = fresh;
    ensureCurrentDirValid();
  } catch (e) {
    showErrorModal('刷新失败', errMessage(e), errCode(e));
  } finally {
    state.loading = false;
    renderAll();
  }
}

async function revealArchive(): Promise<void> {
  const l = state.listing;
  if (!l) return;
  try {
    await api.revealItem(l.path);
  } catch (e) {
    toast(errMessage(e), 'error');
  }
}

async function revealPath(path: string): Promise<void> {
  try {
    await api.revealItem(path);
  } catch (e) {
    toast(errMessage(e), 'error');
  }
}

async function openPathSafe(path: string): Promise<void> {
  try {
    await api.openPath(path);
  } catch (e) {
    toast(errMessage(e), 'error');
  }
}

function openStartupPaths(paths: string[], announce = false): void {
  if (!paths.length) return;
  if (state.listing && paths.length === 1 && state.listing.path === paths[0]) return;
  void openArchive(paths[0]);
  if (announce && paths.length > 1) {
    toast(`已打开第一个压缩包（共 ${paths.length} 个）`, 'info', 2400);
  }
}

function updateDropOverlay(hovering: boolean, paths: string[]): void {
  const overlay = $('drop-overlay');
  state.dragHover = hovering;
  if (!hovering) {
    overlay.classList.remove('show');
    return;
  }
  const names = paths.map((p) => basename(p));
  const allArchives = names.length > 0 && names.every(looksLikeArchiveName);
  const title = allArchives ? '松开以打开压缩包' : '松开以新建压缩包';
  let sub = '拖入压缩包即可打开，拖入其他文件即可新建压缩包';
  if (names.length === 1) {
    sub = allArchives ? `打开「${names[0]}」` : `「${names[0]}」将添加到新的压缩包`;
  } else if (names.length > 1) {
    sub = allArchives ? `将打开「${names[0]}」等 ${names.length} 个压缩包` : `将添加 ${names.length} 个项目到新的压缩包`;
  }
  $('drop-title').textContent = title;
  $('drop-sub').textContent = sub;
  overlay.classList.add('show');
}

async function handleDroppedPaths(paths: string[]): Promise<void> {
  updateDropOverlay(false, []);
  if (!paths.length) return;
  if (state.job) {
    toast('请等待当前任务完成', 'info');
    return;
  }
  if (state.loading) return;
  let probes;
  try {
    probes = await Promise.all(paths.map((p) => api.probePath(p)));
  } catch {
    probes = paths.map(() => ({ isArchive: false, format: null, formatLabel: null, isSplit: false }));
  }
  if (probes.every((p) => p.isArchive)) {
    if (paths.length > 1) toast(`已打开第一个压缩包（共拖入 ${paths.length} 个）`, 'info', 2200);
    await openArchive(paths[0]);
  } else {
    openNewArchiveDialog(paths);
  }
}

// ---------- Jobs, progress modal, results ----------

const JOB_RING_C = 2 * Math.PI * 57;

function jobPhaseTitle(kind: JobState['kind']): string {
  switch (kind) {
    case 'compress':
      return '正在压缩';
    case 'extract':
      return '正在解压';
    case 'test':
      return '正在测试压缩包';
    default:
      return '正在添加文件';
  }
}

function jobIconName(kind: JobState['kind']): string {
  switch (kind) {
    case 'compress':
      return 'archive';
    case 'extract':
      return 'extract';
    case 'test':
      return 'shield';
    default:
      return 'add';
  }
}

function makeProgress(jobId: string, kind: JobState['kind']): ProgressUpdate {
  return {
    jobId,
    kind,
    phase: jobPhaseTitle(kind),
    percent: null,
    currentFile: '',
    processedBytes: 0,
    totalBytes: 0,
    speedBps: 0,
    elapsedMs: 0,
    etaSecs: null,
    filesDone: 0,
    filesTotal: 0,
  };
}

function beginJob(jobId: string, kind: JobState['kind'], extractReq?: ExtractRequest): void {
  state.job = {
    id: jobId,
    kind,
    update: makeProgress(jobId, kind),
    modal: null,
    timer: null,
    done: false,
    extractReq,
  };
  updateToolbar();
  const id = jobId;
  state.job.timer = window.setTimeout(() => {
    const job = state.job;
    if (job && job.id === id && !job.done && !job.modal) showJobModal(job);
  }, 160);
}

function jobModalHtml(kind: JobState['kind']): string {
  return `
    <div class="job-modal">
      <div class="job-ring-wrap">
        <svg class="job-ring" id="job-ring" viewBox="0 0 132 132">
          <defs>
            <linearGradient id="jobGrad" x1="0" y1="0" x2="132" y2="132" gradientUnits="userSpaceOnUse">
              <stop offset="0" stop-color="#1ec7b6" />
              <stop offset="1" stop-color="#1768e0" />
            </linearGradient>
          </defs>
          <circle class="ring-bg" cx="66" cy="66" r="57" />
          <circle class="ring-fg" id="job-ring-fg" cx="66" cy="66" r="57" stroke-dasharray="${JOB_RING_C.toFixed(2)}" stroke-dashoffset="${JOB_RING_C.toFixed(2)}" />
        </svg>
        <div class="job-ring-inner">
          <div class="job-percent" id="job-percent">
            <span class="job-ico" id="job-pct-icon" hidden>${icon(jobIconName(kind), 30)}</span>
            <span id="job-pct-num">0</span><small id="job-pct-sym">%</small>
          </div>
        </div>
      </div>
      <div class="job-phase" id="job-phase">${esc(jobPhaseTitle(kind))}</div>
      <div class="job-file" id="job-file">准备中…</div>
      <div class="job-metrics">
        <div class="job-metric"><span>已处理</span><strong id="job-m-processed">0 B / —</strong></div>
        <div class="job-metric"><span>速度</span><strong id="job-m-speed">—</strong></div>
        <div class="job-metric"><span>剩余时间</span><strong id="job-m-eta">计算中</strong></div>
      </div>
      <div class="job-bar" id="job-bar"><div id="job-bar-fill"></div></div>
      <div class="job-actions">
        <button class="btn btn-secondary" id="job-cancel" type="button">${icon('close', 15)}<span>取消</span></button>
      </div>
    </div>`;
}

function showJobModal(job: JobState): void {
  const handle = showModal({
    bare: true,
    body: jobModalHtml(job.kind),
    width: 500,
    dismissible: false,
    onMount: (modal) => {
      const cancel = qs<HTMLButtonElement>(modal, '#job-cancel');
      cancel.addEventListener('click', () => void cancelCurrentJob());
    },
  });
  job.modal = handle;
  updateJobModal(job);
}

function updateJobModal(job: JobState): void {
  const modal = job.modal?.modal;
  if (!modal) return;
  const p = job.update;
  const determinate = p.percent !== null && p.percent !== undefined;
  const pct = determinate ? Math.max(0, Math.min(100, p.percent as number)) : 0;
  const ring = modal.querySelector<SVGElement>('#job-ring');
  const fg = modal.querySelector<SVGCircleElement>('#job-ring-fg');
  const ico = modal.querySelector<HTMLElement>('#job-pct-icon');
  const num = modal.querySelector<HTMLElement>('#job-pct-num');
  const sym = modal.querySelector<HTMLElement>('#job-pct-sym');
  const phase = modal.querySelector<HTMLElement>('#job-phase');
  const file = modal.querySelector<HTMLElement>('#job-file');
  const processed = modal.querySelector<HTMLElement>('#job-m-processed');
  const speed = modal.querySelector<HTMLElement>('#job-m-speed');
  const eta = modal.querySelector<HTMLElement>('#job-m-eta');
  const bar = modal.querySelector<HTMLElement>('#job-bar');
  const fill = modal.querySelector<HTMLElement>('#job-bar-fill');
  if (ring) ring.classList.toggle('indeterminate', !determinate);
  if (fg) fg.setAttribute('stroke-dashoffset', determinate ? (JOB_RING_C * (1 - pct / 100)).toFixed(2) : (JOB_RING_C * 0.72).toFixed(2));
  if (ico) ico.hidden = determinate;
  if (num) {
    num.hidden = !determinate;
    if (determinate) num.textContent = String(Math.floor(pct));
  }
  if (sym) sym.hidden = !determinate;
  const fileCount = p.filesTotal > 0 ? ` · ${Math.min(p.filesDone, p.filesTotal)}/${p.filesTotal} 个文件` : '';
  if (phase) phase.textContent = `${p.phase || jobPhaseTitle(job.kind)}${fileCount}`;
  if (file) {
    const name = p.currentFile || '准备中…';
    file.textContent = name;
    file.title = name;
  }
  if (processed) processed.textContent = `${fmtSize(p.processedBytes)} / ${p.totalBytes > 0 ? fmtSize(p.totalBytes) : '—'}`;
  if (speed) speed.textContent = p.speedBps > 0 ? `${fmtSize(p.speedBps)}/s` : '—';
  if (eta) eta.textContent = determinate ? fmtDuration(p.etaSecs) : '计算中';
  if (bar) bar.classList.toggle('indeterminate', !determinate);
  if (fill) fill.style.width = determinate ? `${Math.max(2, pct)}%` : '';
}

async function cancelCurrentJob(): Promise<void> {
  const job = state.job;
  if (!job || job.done) return;
  const btn = job.modal?.modal.querySelector<HTMLButtonElement>('#job-cancel');
  if (btn) {
    btn.disabled = true;
    btn.innerHTML = `${icon('refresh', 15)}<span>正在取消…</span>`;
  }
  try {
    await api.cancelJob(job.id);
  } catch {
    /* ignore */
  }
}

function handleJobProgress(p: ProgressUpdate): void {
  const job = state.job;
  if (!job || job.id !== p.jobId || job.done) return;
  job.update = p;
  updateJobModal(job);
}

interface ResultButton {
  label: string;
  icon?: string;
  kind?: 'primary' | 'secondary' | 'danger';
  action: (close: () => void) => void | Promise<void>;
}

interface ResultOptions {
  tone: 'good' | 'error' | 'warn' | 'test';
  icon: string;
  title: string;
  message?: string;
  stats?: { label: string; value: string }[];
  path?: string;
  warnings?: string[];
  buttons: ResultButton[];
  keyhint?: string;
  width?: number;
}

function showResultModal(opts: ResultOptions): ModalHandle {
  const statsHtml = opts.stats?.length
    ? `<div class="result-stats">${opts.stats.map((s) => `<div class="result-stat"><span>${esc(s.label)}</span><strong>${esc(s.value)}</strong></div>`).join('')}</div>`
    : '';
  const body = `<div class="result">
    <div class="result-ico ${opts.tone === 'good' ? '' : opts.tone}">${icon(opts.icon, 32)}</div>
    <h2>${esc(opts.title)}</h2>
    ${opts.message ? `<p>${esc(opts.message)}</p>` : ''}
    ${statsHtml}
    ${opts.path ? `<div class="result-path" title="${esc(opts.path)}">${esc(opts.path)}</div>` : ''}
    ${opts.warnings && opts.warnings.length ? `<div class="result-warnings">${opts.warnings.map((w) => `· ${esc(w)}`).join('<br>')}</div>` : ''}
    <div class="result-foot">${opts.buttons
      .map(
        (b, i) =>
          `<button class="btn ${b.kind === 'primary' ? 'btn-primary' : b.kind === 'danger' ? 'btn-danger' : 'btn-secondary'}" data-rb="${i}" type="button">${b.icon ? icon(b.icon, 16) : ''}<span>${esc(b.label)}</span></button>`,
      )
      .join('')}</div>
    ${opts.keyhint ? `<div class="result-keyhint">${esc(opts.keyhint)}</div>` : ''}
  </div>`;
  return showModal({
    bare: true,
    body,
    width: opts.width ?? 520,
    dismissible: true,
    onMount: (modal, handle) => {
      modal.querySelectorAll<HTMLElement>('[data-rb]').forEach((btn) => {
        btn.addEventListener('click', () => {
          const b = opts.buttons[Number(btn.dataset.rb)];
          if (b) void b.action(() => handle.close());
        });
      });
      const primary = modal.querySelector<HTMLElement>('.result-foot .btn-primary') ?? modal.querySelector<HTMLElement>('.result-foot .btn-secondary');
      if (primary) window.setTimeout(() => primary.focus(), 80);
    },
  });
}

function showErrorModal(title: string, message: string, code?: string): void {
  const extra = code && code !== 'UNKNOWN' && code !== 'INTERNAL' && code !== 'ARCHIVE' && code !== 'IO' ? `（${code}）` : '';
  showResultModal({
    tone: 'error',
    icon: 'alert',
    title,
    message: `${message}${extra}`,
    buttons: [{ label: '完成', kind: 'primary', action: (close) => close() }],
    width: 480,
  });
}

function showCompressResult(res: CompressSummary): void {
  const savings = res.inputBytes > 0 ? 1 - res.outputBytes / res.inputBytes : 0;
  const sav = savingsText(savings);
  const stats = [
    { label: '文件', value: `${res.files} 个` },
    { label: '原始大小', value: fmtSize(res.inputBytes) },
    { label: '压缩包大小', value: fmtSize(res.outputBytes) },
    { label: sav.kind === 'bad' ? '体积变化' : '节省空间', value: sav.kind === 'bad' ? `+${Math.round((res.outputBytes / Math.max(1, res.inputBytes) - 1) * 100)}%` : sav.text.replace('节省 ', '') },
    { label: '耗时', value: fmtElapsed(res.elapsedMs) },
    { label: '线程', value: (res.threads ?? 1) > 1 ? `${res.threads} 线程` : '单线程' },
  ];
  showResultModal({
    tone: 'good',
    icon: 'check',
    title: '压缩完成',
    message: `已将 ${res.files} 个文件压缩为 ${res.format.toUpperCase()} 格式${res.volumes.length ? `，共 ${res.volumes.length} 个分卷` : ''}。`,
    stats,
    path: res.output,
    warnings: res.warnings,
    buttons: [
      { label: '在访达中显示', icon: 'folderOpen', action: (close) => { close(); void revealPath(res.output); } },
      { label: '完成', action: (close) => close() },
      { label: '打开压缩包', icon: 'archive', kind: 'primary', action: (close) => { close(); void openArchive(res.output); } },
    ],
    keyhint: '按 Esc 关闭',
    width: 540,
  });
}

function showExtractResult(res: ExtractSummary): void {
  const stats = [
    { label: '文件', value: `${res.files} 个` },
    { label: '文件夹', value: `${res.dirs} 个` },
    { label: '解压大小', value: fmtSize(res.bytes) },
    { label: '耗时', value: fmtElapsed(res.elapsedMs) },
    { label: '线程', value: (res.threads ?? 1) > 1 ? `${res.threads} 线程` : '单线程' },
  ];
  if (res.skipped > 0) stats.push({ label: '已跳过', value: `${res.skipped} 项` });
  const extra = [res.skipped > 0 ? `跳过 ${res.skipped} 个已存在的项目` : '', res.links > 0 ? `包含 ${res.links} 个链接` : ''].filter(Boolean).join('，');
  const buttons: ResultButton[] = [];
  if (res.dest) {
    buttons.push({ label: '在访达中显示', icon: 'folderOpen', action: (close) => { close(); void revealPath(res.dest as string); } });
  }
  buttons.push({ label: '完成', action: (close) => close() });
  if (res.dest) {
    buttons.push({ label: '打开文件夹', icon: 'folderOpen', kind: 'primary', action: (close) => { close(); void openPathSafe(res.dest as string); } });
  }
  showResultModal({
    tone: 'good',
    icon: 'check',
    title: '解压完成',
    message: `已解压 ${res.files} 个文件${extra ? `，${extra}` : ''}。`,
    stats,
    path: res.dest ?? undefined,
    buttons,
    keyhint: '按 Esc 关闭',
    width: 540,
  });
  if (state.library.prefs.openAfterExtract && res.dest) {
    void openPathSafe(res.dest);
  }
}

function showTestResult(res: ExtractSummary, archiveName: string): void {
  if (!res.testPassed) {
    showErrorModal('测试未通过', '压缩包校验未通过，可能已损坏。');
    return;
  }
  showResultModal({
    tone: 'test',
    icon: 'shield',
    title: '测试通过',
    message: `「${archiveName}」完整无损，未发现错误。`,
    stats: [
      { label: '校验文件', value: `${res.files} 个` },
      { label: '数据量', value: fmtSize(res.bytes) },
      { label: '耗时', value: fmtElapsed(res.elapsedMs) },
    ],
    path: state.listing?.path,
    buttons: [{ label: '完成', kind: 'primary', action: (close) => close() }],
    keyhint: '按 Esc 关闭',
    width: 500,
  });
}

async function refreshAfterAdd(result: AddSummary): Promise<void> {
  const l = state.listing;
  if (!l) return;
  try {
    const fresh = await api.listArchive(l.path, state.archivePassword);
    state.listing = fresh;
    ensureCurrentDirValid();
    renderAll();
  } catch (e) {
    showErrorModal('压缩包已更新，但刷新列表失败', errMessage(e), errCode(e));
    return;
  }
  toast(`已添加 ${result.addedFiles} 个文件${result.addedDirs > 0 ? `、${result.addedDirs} 个文件夹` : ''}（${fmtSize(result.addedBytes)}）`, 'success', 3200);
  if (result.warnings.length) toast(result.warnings.join('；'), 'info', 4200);
}

async function handleJobDone(ev: { jobId: string; kind: string; result: any }): Promise<void> {
  const job = state.job;
  if (!job || job.id !== ev.jobId) return;
  job.done = true;
  if (job.timer !== null) window.clearTimeout(job.timer);
  const modal = job.modal;
  job.modal = null;
  if (modal) modal.close();
  state.job = null;
  updateToolbar();
  if (ev.kind === 'compress') {
    showCompressResult(ev.result as CompressSummary);
  } else if (ev.kind === 'extract') {
    showExtractResult(ev.result as ExtractSummary);
  } else if (ev.kind === 'test') {
    showTestResult(ev.result as ExtractSummary, state.listing?.name ?? '压缩包');
  } else if (ev.kind === 'add') {
    await refreshAfterAdd(ev.result as AddSummary);
  }
}

async function handleJobError(ev: { jobId: string; kind: string; code: string; message: string }): Promise<void> {
  const job = state.job;
  if (!job || job.id !== ev.jobId) return;
  job.done = true;
  if (job.timer !== null) window.clearTimeout(job.timer);
  const modal = job.modal;
  job.modal = null;
  if (modal) modal.close();
  state.job = null;
  updateToolbar();
  if (ev.code === 'CANCELLED') {
    toast('操作已取消', 'info');
    return;
  }
  if ((ev.code === 'NEED_PASSWORD' || ev.code === 'BAD_PASSWORD') && job.kind === 'extract' && job.extractReq) {
    const req = job.extractReq;
    const pw = await askPassword({
      archiveName: state.listing?.name ?? basename(req.path),
      error: ev.code === 'BAD_PASSWORD' ? '密码不正确，请重试' : undefined,
    });
    if (pw === null) return;
    state.archivePassword = pw;
    try {
      const started = await api.startExtract({ ...req, password: pw });
      beginJob(started.jobId, 'extract', { ...req, password: pw });
    } catch (e) {
      showErrorModal('无法开始解压', errMessage(e), errCode(e));
    }
    return;
  }
  if ((ev.code === 'NEED_PASSWORD' || ev.code === 'BAD_PASSWORD') && job.kind === 'test' && state.listing) {
    const pw = await askPassword({
      archiveName: state.listing.name,
      error: ev.code === 'BAD_PASSWORD' ? '密码不正确，请重试' : undefined,
    });
    if (pw === null) return;
    state.archivePassword = pw;
    await startTestJob(pw);
    return;
  }
  showErrorModal('操作未完成', ev.message, ev.code);
}

// ---------- Extract, test, add, delete ----------

function isUnderSelection(path: string, selected: string[]): boolean {
  return selected.some((sel) => path === sel || path.startsWith(sel + '/'));
}

function defaultExtractDest(): string {
  const l = state.listing;
  if (!l) return '';
  const parent = dirname(l.path);
  const base = stripArchiveExt(l.name) || '解压文件';
  return joinPath(parent, base);
}

function defaultExtractDestForSelection(): string {
  return defaultExtractDest();
}

function smartExtractDest(selected: string[]): string {
  const l = state.listing;
  if (!l) return '';
  const parent = dirname(l.path);
  const base = stripArchiveExt(l.name) || '解压文件';
  if (selected.length > 0) return joinPath(parent, base);
  const top = l.entries.filter((e) => e.parent === '');
  if (top.length === 1) {
    if (top[0].isDir) return parent;
    if (l.totalFiles === 1 && l.totalDirs === 0) return parent;
  }
  return joinPath(parent, base);
}

async function requireArchivePassword(): Promise<string | null | undefined> {
  const l = state.listing;
  if (!l) return undefined;
  if (!l.encrypted) return state.archivePassword;
  if (state.archivePassword) return state.archivePassword;
  const pw = await askPassword({ archiveName: l.name, message: `「${l.name}」已加密，请输入密码以继续。` });
  if (pw === null) return undefined;
  state.archivePassword = pw;
  return pw;
}

async function startExtractJob(req: ExtractRequest): Promise<void> {
  if (state.job) {
    toast('请等待当前任务完成', 'info');
    return;
  }
  try {
    const started = await api.startExtract(req);
    beginJob(started.jobId, 'extract', req);
  } catch (e) {
    showErrorModal('无法开始解压', errMessage(e), errCode(e));
  }
}

async function quickExtract(): Promise<void> {
  const l = state.listing;
  if (!l) return;
  if (state.job) {
    toast('请等待当前任务完成', 'info');
    return;
  }
  const pw = await requireArchivePassword();
  if (pw === undefined) return;
  const selected = [...state.selection];
  const dest = smartExtractDest(selected);
  const policy = state.library.prefs.defaultPolicy || 'rename';
  await startExtractJob({ path: l.path, dest, selected, password: pw, policy });
}

async function runTest(): Promise<void> {
  const l = state.listing;
  if (!l) return;
  if (state.job) {
    toast('请等待当前任务完成', 'info');
    return;
  }
  const pw = await requireArchivePassword();
  if (pw === undefined) return;
  await startTestJob(pw);
}

async function startTestJob(pw: string | null | undefined): Promise<void> {
  const l = state.listing;
  if (!l) return;
  try {
    const started = await api.startTest(l.path, pw ?? null);
    beginJob(started.jobId, 'test');
  } catch (e) {
    showErrorModal('无法开始测试', errMessage(e), errCode(e));
  }
}

function openExtractDialog(opts: { scope?: 'all' | 'selected'; dest?: string } = {}): void {
  const l = state.listing;
  if (!l) return;
  if (state.job) {
    toast('请等待当前任务完成', 'info');
    return;
  }
  const sel = [...state.selection];
  const selCount = sel.length;
  let scope: 'all' | 'selected' = opts.scope === 'selected' && selCount > 0 ? 'selected' : 'all';
  const policy = state.library.prefs.defaultPolicy || 'rename';
  let currentPolicy = ['rename', 'overwrite', 'skip'].includes(policy) ? policy : 'rename';
  const needsPw = l.encrypted && !state.archivePassword;
  const initialDest = opts.dest ?? defaultExtractDest();
  const policyHints: Record<string, string> = {
    rename: '遇到同名文件时自动生成「文件名 (2)」，不会覆盖任何现有文件。',
    overwrite: '同名文件会被直接替换，此操作无法撤销。',
    skip: '目标位置已存在的同名文件将保持不变。',
  };
  const body = `
    <div class="field">
      <div class="field-label"><span>解压到</span></div>
      <div class="input-row">
        <input class="input mono" id="ex-dest" value="${esc(initialDest)}" spellcheck="false" autocomplete="off" />
        <button class="btn btn-secondary" id="ex-choose" type="button" style="height:36px">选择…</button>
      </div>
    </div>
    <div class="field">
      <div class="field-label"><span>解压范围</span><span class="opt" id="ex-scope-note"></span></div>
      <div class="segmented" id="ex-scope">
        <button type="button" data-scope="all">全部内容</button>
        <button type="button" data-scope="selected" ${selCount > 0 ? '' : 'disabled'}>选中的 ${selCount} 项</button>
      </div>
    </div>
    <div class="field">
      <div class="field-label"><span>同名文件处理</span></div>
      <div class="segmented" id="ex-policy">
        <button type="button" data-policy="rename">自动重命名</button>
        <button type="button" data-policy="overwrite">覆盖</button>
        <button type="button" data-policy="skip">跳过</button>
      </div>
      <div class="field-hint" id="ex-policy-hint"></div>
    </div>
    ${
      needsPw
        ? `<div class="field">
            <div class="field-label"><span>密码</span></div>
            <div class="input-icon-wrap">
              <input class="input" id="ex-pw" type="password" placeholder="此压缩包已加密，请输入密码" autocomplete="off" spellcheck="false" autofocus />
              <button class="input-eye" id="ex-pw-eye" type="button" title="显示密码">${icon('eye', 16)}</button>
            </div>
            <div class="field-hint" id="ex-pw-hint">密码仅用于本次解压，不会被保存。</div>
          </div>`
        : ''
    }
    <div class="field-hint error" id="ex-error" style="min-height:17px;margin-top:2px"></div>`;
  const footer = `
    <div class="foot-left" id="ex-foot"></div>
    <button class="btn btn-secondary" id="ex-cancel" type="button">取消</button>
    <button class="btn btn-primary" id="ex-start" type="button">${icon('extract', 16)}<span>开始解压</span></button>`;

  showModal({
    title: '解压到指定文件夹',
    subtitle: l.name,
    icon: 'extract',
    width: 560,
    body,
    footer,
    onMount: (modal, handle) => {
      const destInput = qs<HTMLInputElement>(modal, '#ex-dest');
      const errEl = qs<HTMLElement>(modal, '#ex-error');
      const foot = qs<HTMLElement>(modal, '#ex-foot');
      const hint = qs<HTMLElement>(modal, '#ex-policy-hint');
      const scopeNote = qs<HTMLElement>(modal, '#ex-scope-note');
      const scopeBtns = [...modal.querySelectorAll<HTMLButtonElement>('#ex-scope [data-scope]')];
      const policyBtns = [...modal.querySelectorAll<HTMLButtonElement>('#ex-policy [data-policy]')];
      const pwInput = modal.querySelector<HTMLInputElement>('#ex-pw');

      const summarize = (): { files: number; size: number; unknown: boolean } => {
        if (scope === 'all') {
          const unknown = l.entries.some((e) => !e.isDir && !e.sizeKnown);
          const size = l.entries.reduce((acc, e) => acc + (!e.isDir && e.sizeKnown ? e.size : 0), 0);
          return { files: l.totalFiles, size, unknown };
        }
        const files = l.entries.filter((e) => !e.isDir && isUnderSelection(e.path, sel));
        const unknown = files.some((e) => !e.sizeKnown);
        return { files: files.length, size: files.reduce((acc, e) => acc + (e.sizeKnown ? e.size : 0), 0), unknown };
      };

      const paint = (): void => {
        scopeBtns.forEach((b) => b.classList.toggle('active', b.dataset.scope === scope));
        policyBtns.forEach((b) => b.classList.toggle('active', b.dataset.policy === currentPolicy));
        hint.textContent = policyHints[currentPolicy] ?? '';
        const s = summarize();
        scopeNote.textContent = scope === 'selected' ? `仅解压选中的 ${selCount} 项` : `共 ${s.files} 个文件`;
        foot.textContent = `将解压 ${s.files} 个文件${s.unknown ? '' : ` · ${fmtSize(s.size)}`}`;
      };

      scopeBtns.forEach((b) => b.addEventListener('click', () => { if (b.disabled) return; scope = b.dataset.scope as 'all' | 'selected'; paint(); }));
      policyBtns.forEach((b) => b.addEventListener('click', () => { currentPolicy = b.dataset.policy as string; paint(); }));
      destInput.addEventListener('input', () => { destInput.classList.remove('error'); errEl.textContent = ''; });

      qs<HTMLElement>(modal, '#ex-choose').addEventListener('click', async () => {
        try {
          const current = destInput.value.trim() || defaultExtractDest();
          const res = await openDialog({ directory: true, multiple: false, title: '选择解压目标文件夹', defaultPath: dirname(current) });
          const chosen = normalizePaths(res)[0];
          if (chosen) {
            destInput.value = joinPath(chosen, basename(current) || stripArchiveExt(l.name));
            errEl.textContent = '';
          }
        } catch (e) {
          toast(`无法打开文件夹选择器：${errMessage(e)}`, 'error');
        }
      });

      if (pwInput) {
        const eye = qs<HTMLButtonElement>(modal, '#ex-pw-eye');
        eye.addEventListener('click', () => {
          const show = pwInput.type === 'password';
          pwInput.type = show ? 'text' : 'password';
          eye.innerHTML = icon(show ? 'eyeOff' : 'eye', 16);
        });
        pwInput.addEventListener('input', () => {
          pwInput.classList.remove('error');
          errEl.textContent = '';
        });
      }

      qs<HTMLElement>(modal, '#ex-cancel').addEventListener('click', () => handle.close());
      qs<HTMLElement>(modal, '#ex-start').addEventListener('click', () => {
        const dest = destInput.value.trim();
        if (!dest) {
          errEl.textContent = '请填写解压目标文件夹';
          destInput.classList.add('error');
          destInput.focus();
          return;
        }
        let pw: string | null = state.archivePassword;
        if (needsPw) {
          const value = pwInput?.value ?? '';
          if (!value) {
            errEl.textContent = '此压缩包已加密，请输入密码';
            pwInput?.classList.add('error');
            pwInput?.focus();
            return;
          }
          pw = value;
        }
        const selected = scope === 'selected' ? sel : [];
        handle.close();
        void startExtractJob({ path: l.path, dest, selected, password: pw, policy: currentPolicy });
      });
      paint();
    },
  });
}

function pickAddFiles(): void {
  void (async () => {
    try {
      const res = await openDialog({ multiple: true, title: '选择要添加的文件', directory: false });
      const paths = normalizePaths(res);
      if (paths.length > 0) await startAddJob(paths);
    } catch (e) {
      toast(`无法打开文件选择器：${errMessage(e)}`, 'error');
    }
  })();
}

function pickAddFolders(): void {
  void (async () => {
    try {
      const res = await openDialog({ multiple: true, title: '选择要添加的文件夹', directory: true });
      const paths = normalizePaths(res);
      if (paths.length > 0) await startAddJob(paths);
    } catch (e) {
      toast(`无法打开文件夹选择器：${errMessage(e)}`, 'error');
    }
  })();
}

function openAddDialog(): void {
  const l = state.listing;
  if (!l) return;
  if (state.job) {
    toast('请等待当前任务完成', 'info');
    return;
  }
  if (l.format !== 'zip') {
    toast('目前仅支持向 ZIP 压缩包直接添加文件；其他格式请新建压缩包', 'info', 3800);
    return;
  }
  if (l.isSplit) {
    toast('分卷压缩包暂不支持直接添加文件', 'info');
    return;
  }
  showModal({
    title: '添加到压缩包',
    subtitle: `${l.name} · 新文件将追加到现有内容之后`,
    icon: 'add',
    width: 460,
    body: `
      <div class="choice-list">
        <button class="choice-btn" id="add-files" type="button">
          <span class="choice-ico">${icon('filePlus', 19)}</span>
          <span><strong>添加文件…</strong><span>一次可以选择多个文件</span></span>
          <span class="ico arrow">${icon('chevronRight', 16)}</span>
        </button>
        <button class="choice-btn" id="add-folders" type="button">
          <span class="choice-ico">${icon('folderPlus', 19)}</span>
          <span><strong>添加文件夹…</strong><span>文件夹将保留完整目录结构一起加入</span></span>
          <span class="ico arrow">${icon('chevronRight', 16)}</span>
        </button>
      </div>
      ${l.encrypted ? `<div class="field-hint" style="margin-top:10px">当前压缩包已加密，新添加的内容也会使用相同密码保护。</div>` : ''}`,
    footer: `<div class="foot-left"></div><button class="btn btn-secondary" id="add-cancel" type="button">取消</button>`,
    onMount: (modal, handle) => {
      qs<HTMLElement>(modal, '#add-files').addEventListener('click', () => {
        handle.close();
        pickAddFiles();
      });
      qs<HTMLElement>(modal, '#add-folders').addEventListener('click', () => {
        handle.close();
        pickAddFolders();
      });
      qs<HTMLElement>(modal, '#add-cancel').addEventListener('click', () => handle.close());
      window.setTimeout(() => qs<HTMLElement>(modal, '#add-files').focus(), 60);
    },
  });
}

async function startAddJob(sources: string[]): Promise<void> {
  const l = state.listing;
  if (!l || sources.length === 0) return;
  if (state.job) {
    toast('请等待当前任务完成', 'info');
    return;
  }
  const pw = await requireArchivePassword();
  if (pw === undefined) return;
  try {
    const started = await api.startAdd({
      archive: l.path,
      sources,
      password: pw ?? null,
      level: state.library.prefs.defaultLevel,
      method: 'deflate',
    });
    beginJob(started.jobId, 'add');
  } catch (e) {
    showErrorModal('无法添加文件', errMessage(e), errCode(e));
  }
}

let deleting = false;

async function deleteSelected(): Promise<void> {
  const l = state.listing;
  if (!l || state.job || deleting) return;
  if (state.selection.size === 0) {
    toast('请先选择要删除的条目', 'info');
    return;
  }
  if (l.format !== 'zip' || l.isSplit) {
    toast('目前仅支持从普通 ZIP 压缩包中删除条目；其他格式请解压后重新压缩', 'info', 3800);
    return;
  }
  const targets = [...state.selection];
  const run = async (): Promise<void> => {
    if (deleting) return;
    deleting = true;
    try {
      const updated = await api.deleteEntries(l.path, targets, state.archivePassword);
      if (state.listing && state.listing.path === l.path) {
        state.listing = updated;
        ensureCurrentDirValid();
        renderAll();
      }
      toast(`已从压缩包中删除 ${targets.length} 项`, 'success');
    } catch (e) {
      showErrorModal('删除失败', errMessage(e), errCode(e));
    } finally {
      deleting = false;
    }
  };
  if (state.library.prefs.confirmDelete) {
    const ok = await showConfirm({
      title: `删除选中的 ${targets.length} 项？`,
      message: `将从「${l.name}」中永久删除选中的内容（选中文件夹时会同时删除其中的所有文件）。此操作无法撤销。`,
      confirmText: '删除',
      tone: 'danger',
    });
    if (ok) await run();
  } else {
    await run();
  }
}

// ---------- Preview, info ----------

let previewBusy = false;

function previewKindLabel(kind: string): string {
  return kind === 'image' ? '图片预览' : kind === 'text' ? '文本预览' : '二进制预览';
}

function showPreviewModal(res: PreviewResult): void {
  let previewHtml = '';
  if (res.kind === 'image' && res.content) {
    previewHtml = `<div class="preview-body image"><img id="preview-img" alt="${esc(res.name)}" src="data:${res.mime ?? 'image/png'};base64,${res.content}" /></div>`;
  } else if (res.kind === 'image') {
    previewHtml = `<div class="preview-body"><div class="preview-placeholder">${icon('fileImage', 30)}<span>${esc(res.message ?? '无法预览此图片')}</span></div></div>`;
  } else if (res.kind === 'binary' && res.content && res.content.includes('\n')) {
    previewHtml = `<div class="preview-body binary"><pre class="preview-pre">${esc(res.content)}</pre></div>`;
  } else {
    previewHtml = `<div class="preview-body text"><pre class="preview-pre">${esc(res.content ?? '')}</pre></div>`;
  }
  const note = res.message ?? (res.kind === 'text' ? '文件内容以纯文本显示，不会执行其中的任何代码。' : '');
  const body = `<div class="preview-wrap">${previewHtml}${note ? `<div class="preview-note">${esc(note)}</div>` : ''}</div>`;
  const canCopy = res.content !== null && res.kind !== 'image';
  const iconName = res.kind === 'image' ? 'fileImage' : 'fileText';
  showModal({
    title: res.name,
    subtitle: `${fmtSize(res.size)} · ${previewKindLabel(res.kind)}${res.truncated ? ' · 已截断' : ''}`,
    icon: iconName,
    width: 760,
    bodyClass: 'flush',
    dismissible: true,
    body,
    footer: `${canCopy ? `<button class="btn btn-secondary" id="pv-copy" type="button">${icon('copy', 15)}<span>复制文本</span></button>` : ''}<button class="btn btn-primary" id="pv-close" type="button">关闭</button>`,
    onMount: (modal, handle) => {
      const img = modal.querySelector<HTMLImageElement>('#preview-img');
      if (img) {
        img.addEventListener('error', () => {
          const wrap = img.parentElement;
          if (wrap) wrap.innerHTML = `<div class="preview-placeholder">${icon('fileImage', 30)}<span>此图片格式可能不受支持，无法显示预览。</span></div>`;
        });
      }
      modal.querySelector<HTMLElement>('#pv-copy')?.addEventListener('click', () => {
        if (res.content !== null) void copyText(res.content);
      });
      qs<HTMLElement>(modal, '#pv-close').addEventListener('click', () => handle.close());
    },
  });
}

async function previewEntry(entryPath: string): Promise<void> {
  const l = state.listing;
  if (!l || previewBusy) return;
  previewBusy = true;
  try {
    let promptCount = 0;
    for (;;) {
      try {
        const res = await api.previewEntry(l.path, entryPath, state.archivePassword);
        showPreviewModal(res);
        break;
      } catch (e) {
        const code = errCode(e);
        if ((code === 'NEED_PASSWORD' || code === 'BAD_PASSWORD') && promptCount < 6) {
          const pw = await askPassword({
            archiveName: l.name,
            error: promptCount > 0 || code === 'BAD_PASSWORD' ? '密码不正确，请重试' : undefined,
          });
          if (pw === null) break;
          state.archivePassword = pw;
          promptCount++;
          continue;
        }
        showErrorModal('无法预览文件', errMessage(e), code);
        break;
      }
    }
  } finally {
    previewBusy = false;
  }
}

function showInfoDialog(): void {
  const l = state.listing;
  if (!l) return;
  const sav = savingsText(l.ratio);
  const unknownSize = l.entries.some((e) => !e.isDir && !e.sizeKnown);
  const methods = l.methods.length ? l.methods.join(' / ') : '—';
  const cells = [
    { label: '文件数量', value: `${l.totalFiles} 个` },
    { label: '文件夹数量', value: `${l.totalDirs} 个` },
    { label: '原始大小', value: unknownSize ? '—' : fmtSize(l.totalSize) },
    { label: '压缩后大小', value: fmtSize(l.totalCompressed) },
    { label: '压缩率', value: sav.kind === 'neutral' ? '—' : `${sav.text}（${fmtPercent(l.ratio)}）` },
    { label: '压缩算法', value: methods },
  ];
  const rows = [
    { k: '格式', v: `${l.formatLabel}${l.isSplit ? ` · 分卷压缩（${l.volumes.length} 卷）` : ''}` },
    { k: '位置', v: l.path },
    { k: '加密', v: l.encrypted ? '已加密（AES / 密码保护）' : '未加密' },
  ];
  if (l.isSplit) rows.push({ k: '分卷文件', v: l.volumes.join('\n') });
  if (l.comment) rows.push({ k: '注释', v: l.comment });
  if (l.warnings.length) rows.push({ k: '安全提示', v: l.warnings.join('\n') });
  const body = `
    <div class="info-grid">${cells.map((c) => `<div class="info-cell"><span>${esc(c.label)}</span><strong title="${esc(c.value)}">${esc(c.value)}</strong></div>`).join('')}</div>
    <div class="info-rows">${rows.map((r) => `<div class="info-row"><span class="k">${esc(r.k)}</span><span class="v" style="white-space:pre-wrap">${esc(r.v)}</span></div>`).join('')}</div>`;
  showModal({
    title: '压缩包信息',
    subtitle: l.name,
    icon: 'info',
    width: 560,
    body,
    footer: `<button class="btn btn-secondary" id="info-reveal" type="button">${icon('folderOpen', 15)}<span>在访达中显示</span></button><button class="btn btn-primary" id="info-close" type="button">完成</button>`,
    onMount: (modal, handle) => {
      qs<HTMLElement>(modal, '#info-reveal').addEventListener('click', () => {
        handle.close();
        void revealArchive();
      });
      qs<HTMLElement>(modal, '#info-close').addEventListener('click', () => handle.close());
    },
  });
}

// ---------- New archive dialog ----------

function passwordScore(pw: string): number {
  if (!pw) return 0;
  let score = 0;
  if (pw.length >= 6) score++;
  if (pw.length >= 10) score++;
  if (/[A-Za-z]/.test(pw) && /\d/.test(pw)) score++;
  if (/[^A-Za-z0-9]/.test(pw) || (/[a-z]/.test(pw) && /[A-Z]/.test(pw))) score++;
  return Math.min(4, score);
}

function defaultDestFor(items: StagedSource[], fmtKey: string): string {
  if (items.length === 0) return '';
  const first = items[0];
  const baseDir = dirname(first.path);
  const stem = first.isDir ? first.name : stemForArchive(first.name);
  const ext = formatInfo(fmtKey)?.extension ?? fmtKey;
  return joinPath(baseDir, `${stem}.${ext}`);
}

async function openNewArchiveDialog(prefill: string[] = [], formatPref?: string): Promise<void> {
  if (state.job) {
    toast('请等待当前任务完成', 'info');
    return;
  }
  if (state.loading) return;
  const prefs = state.library.prefs;
  const preferred = formatPref && CREATE_FORMATS.some((f) => f.key === formatPref && f.key !== 'rar') ? formatPref : null;
  const initialFormat = preferred ?? (CREATE_FORMATS.some((f) => f.key === prefs.defaultFormat) ? prefs.defaultFormat : 'zip');
  let fmtKey = initialFormat;
  let level = LEVEL_OPTIONS.some((l) => l.level === prefs.defaultLevel) ? prefs.defaultLevel : 5;
  let method = 'deflate';
  let usePassword = false;
  let password = '';
  let confirmPw = '';
  let encryptNames = false;
  let splitValue = '0';
  let splitCustom = '200';
  let splitUnit: 'MB' | 'GB' = 'MB';
  let comment = '';
  const items: StagedSource[] = [];
  let dest = '';
  let destTouched = false;
  let error = '';
  let dialogOpen = true;
  let busy = false;
  let handle: ModalHandle | null = null;

  // Preload dropped / passed paths before showing the dialog.
  if (prefill.length > 0) {
    try {
      const infos = await api.statPaths([...new Set(prefill)]);
      for (const info of infos) {
        if (info.exists) items.push({ path: info.path, name: info.name, isDir: info.isDir, size: info.size, exists: info.exists });
      }
    } catch {
      /* ignore - user can add again */
    }
  }
  const preInfo = formatInfo(fmtKey);
  if (preInfo?.isSingleStream && !(items.length === 1 && !items[0].isDir)) fmtKey = 'zip';
  dest = defaultDestFor(items, fmtKey);

  const isOpen = (): boolean => dialogOpen && !!handle && handle.layer.isConnected && !handle.layer.classList.contains('closing');

  const body = `
    <div class="field">
      <div class="field-label"><span>要压缩的文件</span><span class="opt" id="na-count"></span></div>
      <div class="source-list">
        <div class="source-list-head">
          <span>文件与文件夹</span>
          <div class="mini-actions">
            <button class="mini-btn" id="na-add-files" type="button">${icon('filePlus', 14)}<span>添加文件</span></button>
            <button class="mini-btn" id="na-add-folders" type="button">${icon('folderPlus', 14)}<span>添加文件夹</span></button>
          </div>
        </div>
        <div id="na-sources"></div>
      </div>
    </div>
    <div class="field">
      <div class="field-label"><span>保存为</span><span class="opt">可直接编辑路径</span></div>
      <div class="input-row">
        <input class="input mono" id="na-dest" placeholder="添加文件后自动生成，或点击右侧选择保存位置" spellcheck="false" autocomplete="off" />
        <button class="btn btn-secondary" id="na-choose-dest" type="button" style="height:36px">选择…</button>
      </div>
    </div>
    <div class="field">
      <div class="field-label"><span>压缩格式</span><span class="opt" id="na-fmt-note"></span></div>
      <div class="format-grid" id="na-formats"></div>
    </div>
    <div class="field">
      <div class="field-label"><span>压缩级别</span></div>
      <div class="level-picker">
        <div class="level-seg" id="na-levels"></div>
        <div class="field-hint" id="na-level-hint"></div>
      </div>
    </div>
    <div class="two-col">
      <div class="field">
        <div class="field-label"><span>压缩算法</span><span class="opt">ZIP 专用</span></div>
        <select class="select" id="na-method"></select>
        <div class="field-hint" id="na-method-hint"></div>
      </div>
      <div class="field">
        <div class="field-label"><span>分卷大小</span></div>
        <select class="select" id="na-split">
          ${SPLIT_OPTIONS.map((o) => `<option value="${o.value}">${esc(o.label)}</option>`).join('')}
        </select>
        <div class="input-row" id="na-split-custom-row" hidden style="margin-top:6px">
          <input class="input" id="na-split-custom" type="number" min="1" step="1" value="200" style="flex:1;min-width:0" />
          <select class="select" id="na-split-unit" style="width:82px;flex:none"><option value="MB">MB</option><option value="GB">GB</option></select>
        </div>
        <div class="field-hint" id="na-split-hint">不分卷，生成单个压缩包</div>
      </div>
    </div>
    <div class="form-card">
      <div class="switch-row">
        <div class="switch-text"><strong>密码保护</strong><span id="na-pw-note">使用 AES-256 加密压缩包内容</span></div>
        <button class="switch" id="na-pw-switch" type="button" role="switch" aria-checked="false" title="启用密码保护"></button>
      </div>
      <div class="pw-panel" id="na-pw-panel" hidden>
        <div class="field">
          <div class="field-label"><span>密码</span><span class="opt" id="na-pw-strength"></span></div>
          <div class="input-icon-wrap">
            <input class="input" id="na-pw" type="password" placeholder="输入密码" autocomplete="new-password" spellcheck="false" />
            <button class="input-eye" id="na-pw-eye" type="button" title="显示密码">${icon('eye', 16)}</button>
          </div>
          <div class="pw-meter" id="na-pw-meter" data-score="0"><span></span><span></span><span></span><span></span></div>
        </div>
        <div class="field">
          <div class="field-label"><span>确认密码</span></div>
          <input class="input" id="na-pw2" type="password" placeholder="再次输入密码" autocomplete="new-password" spellcheck="false" />
        </div>
        <div class="switch-row" style="border-top:0;padding-top:2px">
          <div class="switch-text"><strong>同时加密文件名</strong><span id="na-encnames-note">仅 7Z 支持；ZIP 的文件名保持可见</span></div>
          <button class="switch" id="na-encnames" type="button" role="switch" aria-checked="false" title="同时加密文件名"></button>
        </div>
      </div>
    </div>
    <div class="field" id="na-comment-field" style="margin-top:14px">
      <div class="field-label"><span>压缩包注释</span><span class="opt">可选 · ZIP 专用</span></div>
      <input class="input" id="na-comment" placeholder="添加注释，解压时可查看" maxlength="500" autocomplete="off" />
    </div>
    <div class="field-hint error" id="na-error" style="min-height:17px;margin-top:8px"></div>`;
  const footer = `
    <div class="foot-left" id="na-foot-summary"></div>
    <button class="btn btn-secondary" id="na-cancel" type="button">取消</button>
    <button class="btn btn-primary" id="na-start" type="button">${icon('archive', 16)}<span>开始压缩</span></button>`;

  showModal({
    title: '新建压缩包',
    subtitle: '选择要压缩的内容，设置格式与选项',
    icon: 'archive',
    width: 660,
    body,
    footer,
    onClose: () => {
      dialogOpen = false;
    },
    onMount: (modal, h) => {
      handle = h;
      const sourcesEl = qs<HTMLElement>(modal, '#na-sources');
      const destInput = qs<HTMLInputElement>(modal, '#na-dest');
      const formatsEl = qs<HTMLElement>(modal, '#na-formats');
      const levelsEl = qs<HTMLElement>(modal, '#na-levels');
      const levelHint = qs<HTMLElement>(modal, '#na-level-hint');
      const methodSel = qs<HTMLSelectElement>(modal, '#na-method');
      const methodHint = qs<HTMLElement>(modal, '#na-method-hint');
      const splitSel = qs<HTMLSelectElement>(modal, '#na-split');
      const splitCustomRow = qs<HTMLElement>(modal, '#na-split-custom-row');
      const splitCustomInput = qs<HTMLInputElement>(modal, '#na-split-custom');
      const splitUnitSel = qs<HTMLSelectElement>(modal, '#na-split-unit');
      const splitHint = qs<HTMLElement>(modal, '#na-split-hint');
      const pwSwitch = qs<HTMLButtonElement>(modal, '#na-pw-switch');
      const pwPanel = qs<HTMLElement>(modal, '#na-pw-panel');
      const pwNote = qs<HTMLElement>(modal, '#na-pw-note');
      const pwInput = qs<HTMLInputElement>(modal, '#na-pw');
      const pw2Input = qs<HTMLInputElement>(modal, '#na-pw2');
      const pwEye = qs<HTMLButtonElement>(modal, '#na-pw-eye');
      const pwMeter = qs<HTMLElement>(modal, '#na-pw-meter');
      const pwStrength = qs<HTMLElement>(modal, '#na-pw-strength');
      const encSwitch = qs<HTMLButtonElement>(modal, '#na-encnames');
      const encNote = qs<HTMLElement>(modal, '#na-encnames-note');
      const commentField = qs<HTMLElement>(modal, '#na-comment-field');
      const commentInput = qs<HTMLInputElement>(modal, '#na-comment');
      const errorEl = qs<HTMLElement>(modal, '#na-error');
      const countEl = qs<HTMLElement>(modal, '#na-count');
      const footSummary = qs<HTMLElement>(modal, '#na-foot-summary');
      const fmtNote = qs<HTMLElement>(modal, '#na-fmt-note');
      const startBtn = qs<HTMLButtonElement>(modal, '#na-start');
      const cancelBtn = qs<HTMLButtonElement>(modal, '#na-cancel');
      const setError = (msg: string): void => {
        error = msg;
        errorEl.textContent = msg;
      };

      const singleStreamDisabled = (key: string): boolean => {
        if (key === 'rar') return true;
        const info = formatInfo(key);
        return !!info?.isSingleStream && !(items.length === 1 && !items[0].isDir);
      };

      const renderSources = (): void => {
        if (items.length === 0) {
          sourcesEl.innerHTML = `<div class="source-empty">${icon('archive', 24)}<span>还没有添加文件。点击右上角「添加文件」或「添加文件夹」，<br>也可以直接把文件拖到窗口里。</span></div>`;
          return;
        }
        sourcesEl.innerHTML = `<div class="source-items">${items
          .map((item, i) => {
            const spec = fileIconSpec(item.name, item.isDir);
            return `<div class="source-item">
              <span class="s-ico" style="background:${spec.bg};color:${spec.color}">${icon(spec.icon, 16)}</span>
              <span class="s-text"><span class="s-name">${esc(item.name)}</span><span class="s-path" title="${esc(item.path)}">${esc(item.path)}</span></span>
              <span class="s-meta">${item.isDir ? '文件夹' : fmtSize(item.size)}</span>
              <button class="s-remove" data-remove="${i}" type="button" title="移除">${icon('close', 13)}</button>
            </div>`;
          })
          .join('')}</div>`;
      };

      const renderFormats = (): void => {
        formatsEl.innerHTML = CREATE_FORMATS.map((f) => {
          const disabled = singleStreamDisabled(f.key);
          const active = fmtKey === f.key;
          const title = f.key === 'rar' ? 'RAR 仅支持解压' : disabled ? '单文件压缩格式一次只能压缩一个文件' : `${f.label} · ${f.hint}`;
          return `<button class="format-tile ${active ? 'active' : ''}" data-format="${f.key}" type="button" ${disabled ? 'disabled' : ''} title="${esc(title)}"><strong>${esc(f.label)}</strong><span>${esc(f.hint)}</span></button>`;
        }).join('');
      };

      const renderLevels = (): void => {
        levelsEl.innerHTML = LEVEL_OPTIONS.map((l) => `<button type="button" data-level="${l.level}" class="${l.level === level ? 'active' : ''}">${esc(l.label)}</button>`).join('');
        const cur = LEVEL_OPTIONS.find((l) => l.level === level) ?? LEVEL_OPTIONS[3];
        levelHint.textContent = `${cur.label}：${cur.hint}`;
      };

      const renderMethods = (): void => {
        methodSel.innerHTML = ZIP_METHODS.map((m) => `<option value="${m.key}">${esc(m.label)}</option>`).join('');
        methodSel.value = method;
      };

      const sync = (): void => {
        const info = formatInfo(fmtKey);
        const files = items.filter((i) => !i.isDir);
        const total = files.reduce((acc, i) => acc + i.size, 0);
        const dirs = items.length - files.length;
        countEl.textContent = items.length
          ? `${items.length} 项 · ${files.length ? `${files.length} 个文件${dirs ? `、${dirs} 个文件夹` : ''} · ${fmtSize(total)}` : `${dirs} 个文件夹`}`
          : '尚未添加';
        fmtNote.textContent = `${info?.label ?? fmtKey.toUpperCase()} · .${info?.extension ?? fmtKey}`;
        if (destInput.value !== dest) destInput.value = dest;
        formatsEl.querySelectorAll<HTMLButtonElement>('[data-format]').forEach((b) => {
          b.classList.toggle('active', b.dataset.format === fmtKey);
          b.disabled = singleStreamDisabled(b.dataset.format ?? '');
        });
        levelsEl.querySelectorAll<HTMLButtonElement>('[data-level]').forEach((b) => b.classList.toggle('active', Number(b.dataset.level) === level));
        const curLevel = LEVEL_OPTIONS.find((l) => l.level === level) ?? LEVEL_OPTIONS[3];
        levelHint.textContent = `${curLevel.label}：${curLevel.hint}`;
        const isZip = fmtKey === 'zip';
        methodSel.disabled = !isZip;
        const zm = ZIP_METHODS.find((m) => m.key === method) ?? ZIP_METHODS[0];
        methodHint.textContent = isZip ? `${zm.label}：${zm.hint}` : '仅 ZIP 可选择算法，其他格式使用内置算法';
        splitSel.value = splitValue;
        splitCustomRow.hidden = splitValue !== 'custom';
        splitCustomInput.value = splitCustom;
        splitUnitSel.value = splitUnit;
        const splitDisabled = !(formatInfo(fmtKey)?.supportsSplit ?? true);
        splitSel.disabled = splitDisabled;
        if (splitDisabled) {
          splitHint.textContent = '当前格式不支持分卷';
        } else if (splitValue === '0') {
          splitHint.textContent = '不分卷，生成单个压缩包';
        } else if (splitValue === 'custom') {
          splitHint.textContent = `每卷 ${splitCustom || '?'} ${splitUnit}，生成 .001、.002… 分卷`;
        } else {
          const opt = SPLIT_OPTIONS.find((o) => o.value === splitValue);
          splitHint.textContent = `每卷 ${opt?.label ?? splitValue}，生成 .001、.002… 分卷`;
        }
        const canEncrypt = !!info?.supportsEncryption;
        if (!canEncrypt) {
          usePassword = false;
          encryptNames = false;
        }
        pwSwitch.classList.toggle('on', usePassword);
        pwSwitch.classList.toggle('disabled', !canEncrypt);
        pwSwitch.setAttribute('aria-checked', String(usePassword));
        pwSwitch.title = canEncrypt ? '启用密码保护' : '当前格式不支持密码保护';
        pwNote.textContent = !canEncrypt
          ? '当前格式不支持密码保护，请选择 ZIP 或 7Z'
          : fmtKey === 'zip'
            ? '使用 AES-256 加密文件内容（文件名保持可见）'
            : '使用 AES-256 加密文件内容，可选加密文件名';
        pwPanel.hidden = !usePassword;
        const is7z = fmtKey === '7z';
        const encOn = usePassword && is7z && encryptNames;
        encSwitch.classList.toggle('on', encOn);
        encSwitch.classList.toggle('disabled', !(usePassword && is7z));
        encSwitch.setAttribute('aria-checked', String(encOn));
        encNote.textContent = is7z ? '开启后，没有密码将无法查看压缩包内的文件名' : '仅 7Z 支持；ZIP 的文件名保持可见';
        commentField.hidden = !isZip;
        if (commentInput.value !== comment) commentInput.value = comment;
        footSummary.textContent = items.length
          ? files.length
            ? `将压缩 ${files.length} 个文件${dirs ? `、${dirs} 个文件夹` : ''} · ${fmtSize(total)}`
            : `将压缩 ${dirs} 个文件夹`
          : '请先添加要压缩的文件';
        errorEl.textContent = error;
      };

      const updatePwMeter = (): void => {
        const score = passwordScore(password);
        pwMeter.dataset.score = String(score);
        pwStrength.textContent = password ? ['', '较弱', '一般', '较强', '很强'][score] : '';
      };

      const addPaths = async (paths: string[]): Promise<void> => {
        const unique = [...new Set(paths)];
        if (unique.length === 0) return;
        let infos: StatInfo[];
        try {
          infos = await api.statPaths(unique);
        } catch (e) {
          toast(`无法读取文件信息：${errMessage(e)}`, 'error');
          return;
        }
        if (!isOpen()) return;
        let added = 0;
        for (const info of infos) {
          if (!info.exists) {
            toast(`找不到：${info.path}`, 'error');
            continue;
          }
          if (items.some((i) => i.path === info.path)) continue;
          items.push({ path: info.path, name: info.name, isDir: info.isDir, size: info.size, exists: true });
          added++;
        }
        if (added === 0) {
          if (infos.length > 0 && infos.every((i) => i.exists)) toast('这些项目已经在列表中了', 'info', 1800);
          return;
        }
        const prevFmt = fmtKey;
        if (singleStreamDisabled(fmtKey) && fmtKey !== 'rar') fmtKey = 'zip';
        if (!destTouched || !dest) {
          dest = defaultDestFor(items, fmtKey);
        } else if (prevFmt !== fmtKey) {
          dest = ensureUniqueDest(dest, fmtKey);
        }
        error = '';
        renderSources();
        sync();
      };

      const removeItem = (idx: number): void => {
        if (idx < 0 || idx >= items.length) return;
        items.splice(idx, 1);
        const prevFmt = fmtKey;
        if (singleStreamDisabled(fmtKey) && fmtKey !== 'rar') fmtKey = 'zip';
        if (!destTouched || items.length === 0) dest = defaultDestFor(items, fmtKey);
        else if (prevFmt !== fmtKey) dest = ensureUniqueDest(dest, fmtKey);
        error = '';
        renderSources();
        renderFormats();
        sync();
      };

      const changeFormat = (key: string): void => {
        if (singleStreamDisabled(key) || key === fmtKey) return;
        const prev = fmtKey;
        fmtKey = key;
        if (dest) dest = destTouched ? ensureUniqueDest(dest, key) : defaultDestFor(items, key);
        else if (prev !== key) {
          /* no destination yet */
        }
        if (!formatInfo(fmtKey)?.supportsEncryption) {
          usePassword = false;
          encryptNames = false;
        }
        if (fmtKey !== '7z') encryptNames = false;
        error = '';
        renderFormats();
        sync();
      };

      // Static containers rendered once.
      renderLevels();
      renderMethods();
      renderSources();
      renderFormats();
      pwMeter.dataset.score = '0';
      sync();

      // Event wiring.
      sourcesEl.addEventListener('click', (ev) => {
        const btn = (ev.target as HTMLElement).closest<HTMLElement>('[data-remove]');
        if (btn) removeItem(Number(btn.dataset.remove));
      });
      formatsEl.addEventListener('click', (ev) => {
        const btn = (ev.target as HTMLElement).closest<HTMLButtonElement>('[data-format]');
        if (btn && !btn.disabled) changeFormat(btn.dataset.format ?? '');
      });
      levelsEl.addEventListener('click', (ev) => {
        const btn = (ev.target as HTMLElement).closest<HTMLButtonElement>('[data-level]');
        if (!btn) return;
        level = Number(btn.dataset.level);
        error = '';
        sync();
      });

      qs<HTMLElement>(modal, '#na-add-files').addEventListener('click', async () => {
        try {
          const res = await openDialog({ multiple: true, title: '选择要压缩的文件', directory: false });
          const paths = normalizePaths(res);
          if (paths.length) await addPaths(paths);
        } catch (e) {
          toast(`无法打开文件选择器：${errMessage(e)}`, 'error');
        }
      });
      qs<HTMLElement>(modal, '#na-add-folders').addEventListener('click', async () => {
        try {
          const res = await openDialog({ multiple: true, title: '选择要压缩的文件夹', directory: true });
          const paths = normalizePaths(res);
          if (paths.length) await addPaths(paths);
        } catch (e) {
          toast(`无法打开文件夹选择器：${errMessage(e)}`, 'error');
        }
      });

      destInput.addEventListener('input', () => {
        dest = destInput.value;
        destTouched = true;
        if (error) {
          error = '';
          errorEl.textContent = '';
        }
      });

      qs<HTMLElement>(modal, '#na-choose-dest').addEventListener('click', async () => {
        try {
          const info = formatInfo(fmtKey);
          const ext = info?.extension ?? 'zip';
          const defaultPath = dest || defaultDestFor(items, fmtKey) || undefined;
          const res = await saveDialog({
            title: '保存压缩包',
            defaultPath,
            filters: [{ name: `${info?.label ?? '压缩包'} 文件`, extensions: [ext.includes('.') ? ext.split('.').pop() ?? ext : ext] }],
          });
          if (res) {
            dest = ensureUniqueDest(res, fmtKey);
            destTouched = true;
            if (destInput.value !== dest) destInput.value = dest;
            error = '';
            errorEl.textContent = '';
          }
        } catch (e) {
          toast(`无法打开保存对话框：${errMessage(e)}`, 'error');
        }
      });

      methodSel.addEventListener('change', () => {
        method = methodSel.value;
        error = '';
        sync();
      });

      splitSel.addEventListener('change', () => {
        splitValue = splitSel.value;
        error = '';
        sync();
      });
      splitCustomInput.addEventListener('input', () => {
        splitCustom = splitCustomInput.value;
        error = '';
        sync();
      });
      splitUnitSel.addEventListener('change', () => {
        splitUnit = splitUnitSel.value as 'MB' | 'GB';
        error = '';
        sync();
      });

      pwSwitch.addEventListener('click', () => {
        const info = formatInfo(fmtKey);
        if (!info?.supportsEncryption) {
          toast('当前格式不支持密码保护，请选择 ZIP 或 7Z', 'info', 2400);
          return;
        }
        usePassword = !usePassword;
        if (!usePassword) {
          encryptNames = false;
          password = '';
          confirmPw = '';
          pwInput.value = '';
          pw2Input.value = '';
          pwInput.classList.remove('error');
          pw2Input.classList.remove('error');
          updatePwMeter();
        } else {
          window.setTimeout(() => pwInput.focus(), 60);
        }
        error = '';
        sync();
      });
      pwInput.addEventListener('input', () => {
        password = pwInput.value;
        pwInput.classList.remove('error');
        if (error) {
          error = '';
          errorEl.textContent = '';
        }
        updatePwMeter();
      });
      pw2Input.addEventListener('input', () => {
        confirmPw = pw2Input.value;
        pw2Input.classList.remove('error');
        if (error) {
          error = '';
          errorEl.textContent = '';
        }
      });
      pwEye.addEventListener('click', () => {
        const show = pwInput.type === 'password';
        pwInput.type = show ? 'text' : 'password';
        pw2Input.type = show ? 'text' : 'password';
        pwEye.innerHTML = icon(show ? 'eyeOff' : 'eye', 16);
      });
      encSwitch.addEventListener('click', () => {
        if (!(usePassword && fmtKey === '7z')) {
          toast('仅 7Z 格式支持同时加密文件名', 'info', 2200);
          return;
        }
        encryptNames = !encryptNames;
        sync();
      });
      commentInput.addEventListener('input', () => {
        comment = commentInput.value;
      });

      cancelBtn.addEventListener('click', () => {
        if (!busy) handle?.close();
      });

      startBtn.addEventListener('click', async () => {
        if (busy) return;
        setError('');
        if (items.length === 0) {
          setError('请先添加要压缩的文件或文件夹');
          return;
        }
        const info = formatInfo(fmtKey);
        if (!info) {
          setError('请选择压缩格式');
          return;
        }
        if (info.isSingleStream && !(items.length === 1 && !items[0].isDir)) {
          setError(`${info.label} 格式一次只能压缩一个文件，请更换格式或移除多余的项目`);
          return;
        }
        let destValue = destInput.value.trim();
        if (!destValue) {
          setError('请填写压缩包的保存路径');
          destInput.classList.add('error');
          destInput.focus();
          return;
        }
        destValue = ensureUniqueDest(destValue, fmtKey);
        dest = destValue;
        destInput.value = destValue;
        let pw: string | null = null;
        if (usePassword) {
          if (!password) {
            setError('请输入密码，或关闭密码保护');
            pwInput.classList.add('error');
            pwInput.focus();
            return;
          }
          if (password !== confirmPw) {
            setError('两次输入的密码不一致');
            pw2Input.classList.add('error');
            pw2Input.focus();
            return;
          }
          pw = password;
        }
        let splitBytes: number | null = null;
        if (splitValue !== '0') {
          if (splitValue === 'custom') {
            const n = Number(splitCustom);
            if (!isFinite(n) || n <= 0) {
              setError('请输入有效的分卷大小');
              splitCustomInput.focus();
              return;
            }
            splitBytes = Math.round(n * (splitUnit === 'GB' ? 1024 * 1024 * 1024 : 1024 * 1024));
          } else {
            splitBytes = Number(splitValue);
          }
          if (!splitBytes || splitBytes < 64 * 1024) {
            setError('分卷大小不能小于 64 KB');
            return;
          }
        }
        const req: CompressRequest = {
          sources: items.map((i) => i.path),
          dest: destValue,
          format: fmtKey,
          level,
          method: fmtKey === 'zip' ? method : null,
          password: pw,
          encryptNames: pw ? (fmtKey === '7z' ? encryptNames : false) : false,
          splitSize: splitBytes,
          comment: fmtKey === 'zip' ? comment.trim() || null : null,
        };
        busy = true;
        handle?.setDismissible(false);
        startBtn.disabled = true;
        cancelBtn.disabled = true;
        const oldHtml = startBtn.innerHTML;
        startBtn.innerHTML = `${icon('refresh', 16)}<span>正在准备…</span>`;
        try {
          const started = await api.startCompress(req);
          dialogOpen = false;
          handle?.close();
          beginJob(started.jobId, 'compress');
        } catch (e) {
          busy = false;
          handle?.setDismissible(true);
          startBtn.disabled = false;
          cancelBtn.disabled = false;
          startBtn.innerHTML = oldHtml;
          setError(errMessage(e));
        }
      });

      window.setTimeout(() => {
        if (items.length === 0) qs<HTMLElement>(modal, '#na-add-files').focus();
      }, 80);
    },
  });
}

// ---------- Settings dialog ----------

function openSettingsDialog(): void {
  const prefs = state.library.prefs;
  const formatOptions = CREATE_FORMATS.filter((f) => f.key !== 'rar')
    .map((f) => `<option value="${f.key}" ${prefs.defaultFormat === f.key ? 'selected' : ''}>${esc(f.label)}</option>`)
    .join('');
  const levelOptions = LEVEL_OPTIONS.map((l) => `<option value="${l.level}" ${prefs.defaultLevel === l.level ? 'selected' : ''}>${esc(l.label)} — ${esc(l.hint.split('（')[0])}</option>`).join('');
  const policyOptions = [
    { v: 'rename', l: '自动重命名' },
    { v: 'overwrite', l: '覆盖已有文件' },
    { v: 'skip', l: '跳过已有文件' },
  ]
    .map((o) => `<option value="${o.v}" ${prefs.defaultPolicy === o.v ? 'selected' : ''}>${o.l}</option>`)
    .join('');
  const themeOptions = [
    { v: 'system', l: '跟随系统' },
    { v: 'light', l: '浅色' },
    { v: 'dark', l: '深色' },
  ]
    .map((o) => `<option value="${o.v}" ${prefs.theme === o.v ? 'selected' : ''}>${o.l}</option>`)
    .join('');
  const body = `
    <div class="settings-section">
      <div class="settings-title">压缩</div>
      <div class="settings-card">
        <div class="setting-row"><div><div class="s-label">默认压缩格式</div><div class="s-desc">新建压缩包时预先选中的格式</div></div><select class="select" id="st-format">${formatOptions}</select></div>
        <div class="setting-row"><div><div class="s-label">默认压缩级别</div><div class="s-desc">新建压缩包时预先选中的级别</div></div><select class="select" id="st-level">${levelOptions}</select></div>
      </div>
    </div>
    <div class="settings-section">
      <div class="settings-title">解压</div>
      <div class="settings-card">
        <div class="setting-row"><div><div class="s-label">同名文件默认处理</div><div class="s-desc">一键解压时遇到同名文件的做法</div></div><select class="select" id="st-policy">${policyOptions}</select></div>
        <div class="switch-row"><div class="switch-text"><strong>解压完成后自动打开文件夹</strong><span>完成后在访达中打开解压目标位置</span></div><button class="switch" id="st-open-after" type="button" role="switch"></button></div>
        <div class="switch-row"><div class="switch-text"><strong>删除压缩包内文件前确认</strong><span>关闭后删除将立即执行，无法撤销</span></div><button class="switch" id="st-confirm-delete" type="button" role="switch"></button></div>
      </div>
    </div>
    <div class="settings-section">
      <div class="settings-title">外观与列表</div>
      <div class="settings-card">
        <div class="setting-row"><div><div class="s-label">主题</div><div class="s-desc">跟随系统，或固定为浅色 / 深色外观</div></div><select class="select" id="st-theme">${themeOptions}</select></div>
        <div class="switch-row"><div class="switch-text"><strong>在列表中显示隐藏文件</strong><span>显示名称以「.」开头的文件和文件夹</span></div><button class="switch" id="st-hidden" type="button" role="switch"></button></div>
      </div>
    </div>
    <div class="settings-section">
      <div class="settings-title">关于</div>
      <div class="about-box">
        <img src="/icon.png" alt="" />
        <div>
          <strong>轻舟压缩 QingZip ${esc(state.appInfo?.version ?? '1.0.0')}</strong>
          <span>原生 Rust 压缩引擎 · ${esc(state.appInfo?.arch === 'aarch64' ? 'Apple Silicon (ARM64)' : state.appInfo?.arch ?? 'ARM64')} · 不包含 Chromium</span>
        </div>
      </div>
    </div>`;
  showModal({
    title: '设置',
    subtitle: '偏好设置仅保存在这台 Mac 上',
    icon: 'settings',
    width: 590,
    body,
    footer: `<div class="foot-left"><button class="btn btn-secondary btn-sm" id="st-reset" type="button">恢复默认</button></div><button class="btn btn-primary" id="st-done" type="button">完成</button>`,
    onMount: (modal, handle) => {
      const bindSwitch = (id: string, key: 'openAfterExtract' | 'confirmDelete' | 'showHiddenFiles'): void => {
        const btn = qs<HTMLButtonElement>(modal, `#${id}`);
        btn.classList.toggle('on', state.library.prefs[key]);
        btn.setAttribute('aria-checked', String(state.library.prefs[key]));
        btn.addEventListener('click', () => {
          state.library.prefs[key] = !state.library.prefs[key];
          btn.classList.toggle('on', state.library.prefs[key]);
          btn.setAttribute('aria-checked', String(state.library.prefs[key]));
          persistLibrary();
          if (key === 'showHiddenFiles' && state.listing) {
            renderFileList();
            pruneSelectionToVisible();
            updateToolbar();
            renderStatus();
          }
        });
      };
      bindSwitch('st-open-after', 'openAfterExtract');
      bindSwitch('st-confirm-delete', 'confirmDelete');
      bindSwitch('st-hidden', 'showHiddenFiles');

      qs<HTMLSelectElement>(modal, '#st-format').addEventListener('change', (ev) => {
        state.library.prefs.defaultFormat = (ev.target as HTMLSelectElement).value;
        persistLibrary();
      });
      qs<HTMLSelectElement>(modal, '#st-level').addEventListener('change', (ev) => {
        state.library.prefs.defaultLevel = Number((ev.target as HTMLSelectElement).value);
        persistLibrary();
      });
      qs<HTMLSelectElement>(modal, '#st-policy').addEventListener('change', (ev) => {
        state.library.prefs.defaultPolicy = (ev.target as HTMLSelectElement).value;
        persistLibrary();
      });
      qs<HTMLSelectElement>(modal, '#st-theme').addEventListener('change', (ev) => {
        state.library.prefs.theme = (ev.target as HTMLSelectElement).value;
        applyTheme();
        persistLibrary();
      });
      qs<HTMLElement>(modal, '#st-done').addEventListener('click', () => handle.close());
      qs<HTMLElement>(modal, '#st-reset').addEventListener('click', () => {
        state.library.prefs = { ...DEFAULT_PREFS };
        applyTheme();
        persistLibrary();
        handle.close();
        window.setTimeout(() => openSettingsDialog(), 140);
        toast('已恢复默认设置', 'success', 1800);
      });
    },
  });
}

// ---------- Window helpers ----------

async function closeCurrentWindow(): Promise<void> {
  try {
    await CURRENT_WINDOW.close();
  } catch {
    /* ignore */
  }
}

async function openSettingsWindowFromMenu(): Promise<void> {
  closeContextMenu();
  try {
    await api.openSettingsWindow();
  } catch (e) {
    toast(errMessage(e), 'error');
  }
}

// ---------- Archive window event wiring & keyboard ----------

function clearSearch(): void {
  const input = $('ac-search-input') as HTMLInputElement;
  state.search = '';
  input.value = '';
  state.selection.clear();
  state.anchorPath = null;
  $('ac-search-clear').hidden = true;
  if (state.listing) {
    renderFileList();
    updateToolbar();
    renderStatus();
  }
}

function bindArchiveSearch(input: HTMLInputElement, clearBtn: HTMLElement): void {
  input.addEventListener('input', () => {
    if (!state.listing) return;
    state.search = input.value;
    clearBtn.hidden = state.search.length === 0;
    state.selection.clear();
    state.anchorPath = null;
    renderFileList();
    updateToolbar();
    renderStatus();
  });
  input.addEventListener('keydown', (ev) => {
    if (ev.key === 'Escape') {
      ev.preventDefault();
      ev.stopPropagation();
      if (input.value) clearSearch();
      else input.blur();
    }
  });
  clearBtn.addEventListener('click', () => {
    clearSearch();
    input.focus();
  });
}

function moveSelectionByKeyboard(delta: number, extend: boolean): void {
  const list = state.lastVisible;
  if (!list.length) return;
  let idx = list.findIndex((e) => e.path === state.anchorPath);
  if (idx < 0) idx = list.findIndex((e) => state.selection.has(e.path));
  const next = idx < 0 ? (delta > 0 ? 0 : list.length - 1) : Math.max(0, Math.min(list.length - 1, idx + delta));
  const target = list[next];
  if (extend && state.anchorPath) {
    const a = list.findIndex((e) => e.path === state.anchorPath);
    const lo = a < 0 ? next : Math.min(a, next);
    const hi = a < 0 ? next : Math.max(a, next);
    state.selection = new Set(list.slice(lo, hi + 1).map((e) => e.path));
  } else {
    state.selection = new Set([target.path]);
    state.anchorPath = target.path;
  }
  updateSelectionUI();
  const row = document.querySelector<HTMLElement>(`#ac-file-list .row[data-path="${CSS.escape(target.path)}"]`);
  row?.scrollIntoView({ block: 'nearest' });
}

function toggleTreeDir(dir: string): void {
  if (dir === '') return;
  if (state.expandedDirs.has(dir)) state.expandedDirs.delete(dir);
  else state.expandedDirs.add(dir);
  renderTree();
}

function previewSelectedFromToolbar(): void {
  const sel = selectedEntries();
  if (sel.length === 1 && !sel[0].isDir) void previewEntry(sel[0].path);
}

let lastParentNav = 0;
let lastDragStartedAt = 0;

async function beginDragOut(paths: string[]): Promise<void> {
  const l = state.listing;
  if (!l || state.loading || state.job || paths.length === 0) return;
  if (l.encrypted && !state.archivePassword) {
    toast('此压缩包已加密，请先预览或解压一次输入密码后再拖出', 'info', 3600);
    return;
  }
  lastDragStartedAt = Date.now();
  try {
    await api.startDragOut(l.path, paths, state.archivePassword);
  } catch (e) {
    toast(errMessage(e), 'error', 3600);
  }
}

function wireArchiveEvents(): void {
  // Titlebar and toolbar.
  $('ac-title-fav').addEventListener('click', () => void toggleFavorite());
  $('actb-open').addEventListener('click', () => void pickAndOpenArchive());
  $('actb-extract').addEventListener('click', () => void quickExtract());
  $('actb-extract-menu').addEventListener('click', (ev) => {
    ev.stopPropagation();
    openCaretMenu();
  });
  $('actb-new').addEventListener('click', () => void openNewArchiveDialog());
  $('actb-add').addEventListener('click', () => openAddDialog());
  $('actb-delete').addEventListener('click', () => void deleteSelected());
  $('actb-test').addEventListener('click', () => void runTest());
  $('actb-preview').addEventListener('click', () => previewSelectedFromToolbar());
  $('actb-more').addEventListener('click', (ev) => {
    ev.stopPropagation();
    openMoreMenu();
  });
  $('actb-reveal').addEventListener('click', () => void revealArchive());
  $('actb-close').addEventListener('click', () => void closeCurrentWindow());

  // Folder tree.
  const tree = $('ac-tree');
  tree.addEventListener('click', (ev) => {
    const target = ev.target as HTMLElement;
    const toggle = target.closest<HTMLElement>('[data-tree-toggle]');
    if (toggle) {
      ev.stopPropagation();
      if (toggle.classList.contains('empty')) return;
      toggleTreeDir(toggle.dataset.treeToggle ?? '');
      return;
    }
    const row = target.closest<HTMLElement>('[data-tree-dir]');
    if (!row) return;
    goToDir(row.dataset.treeDir ?? '');
  });
  $('ac-tree-collapse').addEventListener('click', () => {
    state.expandedDirs = new Set(['']);
    expandAncestors(state.currentDir);
    renderTree();
  });

  // Breadcrumbs and table sorting.
  $('ac-crumbs').addEventListener('click', (ev) => {
    const crumb = (ev.target as HTMLElement).closest<HTMLElement>('[data-crumb]');
    if (!crumb) return;
    goToDir(crumb.dataset.crumb ?? '');
  });
  $('ac-table-head').addEventListener('click', (ev) => {
    const th = (ev.target as HTMLElement).closest<HTMLElement>('[data-sort]');
    if (!th) return;
    const key = th.dataset.sort as AppState['sortKey'];
    if (!['name', 'size', 'compressed', 'modified'].includes(key)) return;
    if (state.sortKey === key) {
      state.sortDir = state.sortDir === 'asc' ? 'desc' : 'asc';
    } else {
      state.sortKey = key;
      state.sortDir = key === 'name' ? 'asc' : 'desc';
    }
    renderTableHead();
    renderFileList();
  });

  // File list.
  const fileList = $('ac-file-list');
  let dragCandidate: { x: number; y: number; paths: string[]; active: boolean } | null = null;
  fileList.addEventListener('pointerdown', (ev) => {
    if (ev.button !== 0) {
      dragCandidate = null;
      return;
    }
    const row = (ev.target as HTMLElement).closest<HTMLElement>('.row[data-path]');
    if (!row || row.classList.contains('parent-row')) {
      dragCandidate = null;
      return;
    }
    const path = row.dataset.path ?? '';
    const paths = state.selection.has(path) ? [...state.selection] : [path];
    dragCandidate = { x: ev.clientX, y: ev.clientY, paths, active: true };
  });
  window.addEventListener('pointermove', (ev) => {
    if (!dragCandidate || !dragCandidate.active) return;
    if ((ev.buttons & 1) === 0) {
      dragCandidate = null;
      return;
    }
    if (Math.hypot(ev.clientX - dragCandidate.x, ev.clientY - dragCandidate.y) < 4) return;
    const paths = dragCandidate.paths;
    dragCandidate.active = false;
    void beginDragOut(paths);
  });
  window.addEventListener('pointerup', () => {
    dragCandidate = null;
  });
  window.addEventListener('pointercancel', () => {
    dragCandidate = null;
  });
  fileList.addEventListener('click', (ev) => {
    if (Date.now() - lastDragStartedAt < 350) return;
    const target = ev.target as HTMLElement;
    const row = target.closest<HTMLElement>('.row');
    if (!row) {
      if (state.selection.size > 0) {
        state.selection.clear();
        state.anchorPath = null;
        updateSelectionUI();
      }
      return;
    }
    if (row.classList.contains('parent-row')) {
      ev.preventDefault();
      // Single click on ".." goes up. Ignore the second click of an accidental double click
      // so we don't jump two levels at once.
      const now = Date.now();
      if (now - lastParentNav > 380) {
        lastParentNav = now;
        goUp();
      }
      return;
    }
    const path = row.dataset.path ?? '';
    const meta = ev.metaKey || ev.ctrlKey;
    const shift = ev.shiftKey;
    if (shift && state.anchorPath) {
      const list = state.lastVisible;
      const a = list.findIndex((e) => e.path === state.anchorPath);
      const b = list.findIndex((e) => e.path === path);
      if (a >= 0 && b >= 0) {
        const lo = Math.min(a, b);
        const hi = Math.max(a, b);
        const range = list.slice(lo, hi + 1).map((e) => e.path);
        state.selection = meta ? new Set([...state.selection, ...range]) : new Set(range);
        updateSelectionUI();
        fileList.focus({ preventScroll: true });
        return;
      }
    }
    if (meta) {
      if (state.selection.has(path)) state.selection.delete(path);
      else state.selection.add(path);
      state.anchorPath = path;
    } else {
      state.selection = new Set([path]);
      state.anchorPath = path;
    }
    updateSelectionUI();
    fileList.focus({ preventScroll: true });
  });

  fileList.addEventListener('dblclick', (ev) => {
    const row = (ev.target as HTMLElement).closest<HTMLElement>('.row');
    if (!row || !state.listing || row.classList.contains('parent-row')) return;
    const entry = state.listing.entries.find((e) => e.path === row.dataset.path);
    if (!entry) return;
    if (entry.isDir) goToDir(entry.path);
    else void previewEntry(entry.path);
  });

  fileList.addEventListener('contextmenu', (ev) => {
    ev.preventDefault();
    const target = ev.target as HTMLElement;
    const row = target.closest<HTMLElement>('.row');
    if (!state.listing) return;
    if (!row || row.classList.contains('parent-row')) {
      showBlankMenu(ev.clientX, ev.clientY);
      return;
    }
    const entry = state.listing.entries.find((e) => e.path === row.dataset.path);
    if (!entry) return;
    if (!state.selection.has(entry.path)) {
      state.selection = new Set([entry.path]);
      state.anchorPath = entry.path;
      updateSelectionUI();
    }
    showEntryMenu(ev.clientX, ev.clientY, entry);
  });

  // Search box.
  const acSearchInput = $('ac-search-input') as HTMLInputElement;
  bindArchiveSearch(acSearchInput, $('ac-search-clear'));
  $('ac-search-box').addEventListener('click', (ev) => {
    if (ev.target === acSearchInput) return;
    if (state.listing && !state.loading) acSearchInput.focus();
  });

  document.addEventListener('keydown', (ev) => {
    if (modalStack.length > 0) return;
    const mod = ev.metaKey || ev.ctrlKey;
    const key = ev.key.toLowerCase();
    const target = ev.target as HTMLElement | null;
    const typing = !!target && (target.tagName === 'INPUT' || target.tagName === 'TEXTAREA' || target.tagName === 'SELECT' || target.isContentEditable);
    const onControl = !!target && (target.tagName === 'BUTTON' || !!target.closest('button, a, [role="button"]'));

    if (key === 'escape') {
      if (!($('context-menu') as HTMLElement).hidden) {
        ev.preventDefault();
        closeContextMenu();
        return;
      }
    }
    if (mod && key === 'o') {
      ev.preventDefault();
      void pickAndOpenArchive();
      return;
    }
    if (mod && key === 'n') {
      ev.preventDefault();
      void openNewArchiveDialog();
      return;
    }
    if (mod && key === 'e') {
      ev.preventDefault();
      if (state.listing) void quickExtract();
      return;
    }
    if (mod && key === 'f') {
      if (state.listing) {
        ev.preventDefault();
        acSearchInput.focus();
        acSearchInput.select();
      }
      return;
    }
    if (mod && key === 'a') {
      if (state.listing && !typing) {
        ev.preventDefault();
        selectAllVisible();
      }
      return;
    }
    if (typing || !state.listing) {
      if (mod && key === 'arrowup' && state.listing) {
        ev.preventDefault();
        goUp();
      }
      return;
    }
    if (mod && key === 'arrowup') {
      ev.preventDefault();
      goUp();
      return;
    }
    if (key === 'arrowleft' && !onControl && state.currentDir) {
      ev.preventDefault();
      goUp();
      return;
    }
    if (key === 'backspace' && mod) {
      ev.preventDefault();
      goUp();
      return;
    }
    if ((key === 'enter' || key === ' ') && !onControl) {
      const sel = selectedEntries();
      if (sel.length === 1) {
        ev.preventDefault();
        if (sel[0].isDir) goToDir(sel[0].path);
        else void previewEntry(sel[0].path);
      }
      return;
    }
    if (key === 'backspace' || key === 'delete') {
      if (state.selection.size > 0) {
        ev.preventDefault();
        void deleteSelected();
      }
      return;
    }
    if (key === 'arrowdown' || key === 'arrowup') {
      if (onControl) return;
      ev.preventDefault();
      moveSelectionByKeyboard(key === 'arrowdown' ? 1 : -1, ev.shiftKey);
      return;
    }
  });
}

// ---------- Settings window ----------

let prefsSaveTimer: number | null = null;

function scheduleSavePrefs(): void {
  if (prefsSaveTimer !== null) window.clearTimeout(prefsSaveTimer);
  prefsSaveTimer = window.setTimeout(() => {
    prefsSaveTimer = null;
    void api.savePrefs(state.library.prefs).catch(() => {});
  }, 100);
}

async function reloadPrefsFromDisk(): Promise<void> {
  try {
    const lib = await api.loadLibrary();
    state.library = {
      recents: Array.isArray(lib.recents) ? lib.recents : [],
      favorites: Array.isArray(lib.favorites) ? lib.favorites : [],
      prefs: { ...DEFAULT_PREFS, ...(lib.prefs ?? {}) },
    };
  } catch {
    /* keep current prefs */
  }
}

function renderSettingsPage(): void {
  const prefs = state.library.prefs;
  const formatOptions = CREATE_FORMATS.filter((f) => f.key !== 'rar')
    .map((f) => `<option value="${f.key}" ${prefs.defaultFormat === f.key ? 'selected' : ''}>${esc(f.label)}</option>`)
    .join('');
  const levelOptions = LEVEL_OPTIONS.map((l) => `<option value="${l.level}" ${prefs.defaultLevel === l.level ? 'selected' : ''}>${esc(l.label)} — ${esc(l.hint.split('（')[0])}</option>`).join('');
  const policyOptions = [
    { v: 'rename', l: '自动重命名' },
    { v: 'overwrite', l: '覆盖已有文件' },
    { v: 'skip', l: '跳过已有文件' },
  ]
    .map((o) => `<option value="${o.v}" ${prefs.defaultPolicy === o.v ? 'selected' : ''}>${o.l}</option>`)
    .join('');
  const themeOptions = [
    { v: 'system', l: '跟随系统' },
    { v: 'light', l: '浅色' },
    { v: 'dark', l: '深色' },
  ]
    .map((o) => `<option value="${o.v}" ${prefs.theme === o.v ? 'selected' : ''}>${o.l}</option>`)
    .join('');
  const info = state.appInfo;
  const archLabel = info?.arch === 'aarch64' ? 'Apple Silicon (ARM64)' : info?.arch ?? 'ARM64';
  const version = info?.version ?? '1.0.0';

  $('settings-content').innerHTML = `
    <div class="settings-section">
      <div class="settings-title">压缩</div>
      <div class="settings-card">
        <div class="setting-row"><div><div class="s-label">默认压缩格式</div><div class="s-desc">新建压缩包时预先选中的格式</div></div><select class="select" id="st-format">${formatOptions}</select></div>
        <div class="setting-row"><div><div class="s-label">默认压缩级别</div><div class="s-desc">新建压缩包时预先选中的级别</div></div><select class="select" id="st-level">${levelOptions}</select></div>
      </div>
    </div>
    <div class="settings-section">
      <div class="settings-title">解压</div>
      <div class="settings-card">
        <div class="setting-row"><div><div class="s-label">同名文件默认处理</div><div class="s-desc">一键解压时遇到同名文件的做法</div></div><select class="select" id="st-policy">${policyOptions}</select></div>
        <div class="switch-row"><div class="switch-text"><strong>解压完成后自动打开文件夹</strong><span>完成后在访达中打开解压目标位置</span></div><button class="switch" id="st-open-after" type="button" role="switch"></button></div>
      </div>
    </div>
    <div class="settings-section">
      <div class="settings-title">外观与列表</div>
      <div class="settings-card">
        <div class="setting-row"><div><div class="s-label">主题</div><div class="s-desc">跟随系统，或固定为浅色 / 深色外观</div></div><select class="select" id="st-theme">${themeOptions}</select></div>
        <div class="switch-row"><div class="switch-text"><strong>在列表中显示隐藏文件</strong><span>显示名称以「.」开头的文件和文件夹</span></div><button class="switch" id="st-hidden" type="button" role="switch"></button></div>
      </div>
    </div>
    <div class="settings-section">
      <div class="settings-title">文件关联</div>
      <div class="assoc-box">
        <div class="assoc-ico"><span data-ico="link" data-size="18" data-color="#F27A3D"></span></div>
        <div class="assoc-text"><strong>在访达中右键压缩包 → 打开方式 → 轻zip</strong><span>若「打开方式」中没有轻zip，点击左下角「注册文件关联」刷新系统登记。</span></div>
      </div>
    </div>
    <div class="settings-section">
      <div class="settings-title">关于</div>
      <div class="about-box">
        <img src="/icon.png" alt="" />
        <div>
          <strong>轻zip · qzip ${esc(version)}</strong>
          <span>原生 Rust 引擎 · ${esc(archLabel)} · 不含 Chromium</span>
        </div>
      </div>
    </div>`;
  hydrateIcons($('settings-content'));

  const bindSwitch = (id: string, key: 'openAfterExtract' | 'confirmDelete' | 'showHiddenFiles'): void => {
    const btn = qs<HTMLButtonElement>(document, `#${id}`);
    btn.classList.toggle('on', state.library.prefs[key]);
    btn.setAttribute('aria-checked', String(state.library.prefs[key]));
    btn.addEventListener('click', () => {
      state.library.prefs[key] = !state.library.prefs[key];
      btn.classList.toggle('on', state.library.prefs[key]);
      btn.setAttribute('aria-checked', String(state.library.prefs[key]));
      scheduleSavePrefs();
    });
  };
  bindSwitch('st-open-after', 'openAfterExtract');
  bindSwitch('st-hidden', 'showHiddenFiles');

  qs<HTMLSelectElement>(document, '#st-format').addEventListener('change', (ev) => {
    state.library.prefs.defaultFormat = (ev.target as HTMLSelectElement).value;
    scheduleSavePrefs();
  });
  qs<HTMLSelectElement>(document, '#st-level').addEventListener('change', (ev) => {
    state.library.prefs.defaultLevel = Number((ev.target as HTMLSelectElement).value);
    scheduleSavePrefs();
  });
  qs<HTMLSelectElement>(document, '#st-policy').addEventListener('change', (ev) => {
    state.library.prefs.defaultPolicy = (ev.target as HTMLSelectElement).value;
    scheduleSavePrefs();
  });
  qs<HTMLSelectElement>(document, '#st-theme').addEventListener('change', (ev) => {
    state.library.prefs.theme = (ev.target as HTMLSelectElement).value;
    applyTheme();
    scheduleSavePrefs();
  });

  qs<HTMLButtonElement>(document, '#set-done').addEventListener('click', () => {
    if (prefsSaveTimer !== null) {
      window.clearTimeout(prefsSaveTimer);
      prefsSaveTimer = null;
      void api.savePrefs(state.library.prefs).finally(() => void closeCurrentWindow());
    } else {
      void closeCurrentWindow();
    }
  });
  const registerBtn = qs<HTMLButtonElement>(document, '#set-register');
  registerBtn.addEventListener('click', async () => {
    registerBtn.disabled = true;
    try {
      const msg = await api.registerFileAssociations();
      toast(msg, 'success', 4200);
    } catch (e) {
      toast(errMessage(e), 'error', 4200);
    } finally {
      registerBtn.disabled = false;
    }
  });
  const finderBtn = qs<HTMLButtonElement>(document, '#set-finder');
  finderBtn.addEventListener('click', async () => {
    finderBtn.disabled = true;
    try {
      const msg = await api.installFinderQuickAction();
      toast(msg, 'success', 4600);
    } catch (e) {
      toast(errMessage(e), 'error', 4200);
    } finally {
      finderBtn.disabled = false;
    }
  });
}

async function init(): Promise<void> {
  hydrateIcons(document);
  try {
    const [lib, formats, info] = await Promise.all([api.loadLibrary(), api.getFormats(), api.appInfo()]);
    state.library = {
      recents: Array.isArray(lib.recents) ? lib.recents : [],
      favorites: Array.isArray(lib.favorites) ? lib.favorites : [],
      prefs: { ...DEFAULT_PREFS, ...(lib.prefs ?? {}) },
    };
    state.formats = formats;
    state.appInfo = info;
  } catch (e) {
    toast(`初始化部分数据失败：${errMessage(e)}`, 'error');
  }
  applyTheme();

  if (ARCHIVE_WINDOW) {
    $('settings-shell').hidden = true;
    $('archive-shell').hidden = false;
    wireArchiveEvents();
    await Promise.all([onJobProgress(handleJobProgress), onJobDone(handleJobDone), onJobError(handleJobError)]);
    await onFileDrop(
      (paths) => void handleDroppedPaths(paths),
      (hovering, paths) => updateDropOverlay(hovering, paths),
    );
    window.addEventListener('focus', () => {
      void reloadPrefsFromDisk().then(() => {
        applyTheme();
        if (state.listing) {
          renderTree();
          renderFileList();
          renderStatus();
        }
      });
    });
    if (INITIAL_ARCHIVE) {
      await openArchive(INITIAL_ARCHIVE);
      if (state.listing && INITIAL_EXTRACT) {
        setTimeout(() => void quickExtract(), 300);
      }
    } else {
      renderAll();
      if (INITIAL_SOURCES.length > 0 || URL_PARAMS.get('new') === '1') {
        void openNewArchiveDialog(INITIAL_SOURCES, INITIAL_FORMAT ?? undefined);
      }
    }
  } else {
    $('archive-shell').hidden = true;
    $('settings-shell').hidden = false;
    renderSettingsPage();
    document.addEventListener('keydown', (ev) => {
      if (ev.key === 'Escape' && modalStack.length === 0) {
        void closeCurrentWindow();
      }
    });
  }
}

void init();
