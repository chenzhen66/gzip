import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import { getCurrentWebview } from '@tauri-apps/api/webview';

export interface ArchiveEntryInfo {
  path: string;
  name: string;
  parent: string;
  isDir: boolean;
  size: number;
  sizeKnown: boolean;
  compressedSize: number;
  modifiedMs: number | null;
  crc32: number | null;
  method: string | null;
  encrypted: boolean;
  rawIndex: number | null;
  implicit: boolean;
}

export interface ArchiveListing {
  path: string;
  name: string;
  format: string;
  formatLabel: string;
  entries: ArchiveEntryInfo[];
  totalFiles: number;
  totalDirs: number;
  totalSize: number;
  totalCompressed: number;
  compressedKnown: boolean;
  archiveSize: number;
  ratio: number;
  comment: string | null;
  encrypted: boolean;
  isSplit: boolean;
  volumes: string[];
  methods: string[];
  warnings: string[];
  entryCountRaw: number;
}

export interface PreviewResult {
  kind: 'text' | 'image' | 'binary';
  name: string;
  size: number;
  truncated: boolean;
  content: string | null;
  mime: string | null;
  message: string | null;
}

export interface ExtractSummary {
  dest: string | null;
  files: number;
  dirs: number;
  bytes: number;
  skipped: number;
  links: number;
  elapsedMs: number;
  threads?: number;
  testOnly: boolean;
  testPassed: boolean;
}

export interface CompressSummary {
  output: string;
  volumes: string[];
  files: number;
  dirs: number;
  inputBytes: number;
  outputBytes: number;
  elapsedMs: number;
  threads?: number;
  format: string;
  warnings: string[];
}

export interface AddSummary {
  output: string;
  addedFiles: number;
  addedDirs: number;
  addedBytes: number;
  elapsedMs: number;
  warnings: string[];
}

export interface ProgressUpdate {
  jobId: string;
  kind: string;
  phase: string;
  percent: number | null;
  currentFile: string;
  processedBytes: number;
  totalBytes: number;
  speedBps: number;
  elapsedMs: number;
  etaSecs: number | null;
  filesDone: number;
  filesTotal: number;
}

export interface AppErrorShape {
  code: string;
  message: string;
}

export function isAppError(e: unknown): e is AppErrorShape {
  return typeof e === 'object' && e !== null && 'code' in e && 'message' in e;
}

export function errCode(e: unknown): string {
  return isAppError(e) ? e.code : 'UNKNOWN';
}

export function errMessage(e: unknown): string {
  if (isAppError(e)) return e.message;
  if (e instanceof Error) return e.message;
  return String(e);
}

export interface FormatInfo {
  key: string;
  label: string;
  extension: string;
  canCreate: boolean;
  supportsEncryption: boolean;
  supportsAppend: boolean;
  supportsDelete: boolean;
  supportsSplit: boolean;
  isSingleStream: boolean;
}

export interface RecentItem {
  path: string;
  name: string;
  format: string;
  formatLabel: string;
  size: number;
  archiveSize: number;
  addedAt: number;
  lastOpenedAt: number;
}

export interface Prefs {
  defaultFormat: string;
  defaultLevel: number;
  defaultPolicy: string;
  openAfterExtract: boolean;
  confirmDelete: boolean;
  showHiddenFiles: boolean;
  theme: string;
}

export interface Library {
  recents: RecentItem[];
  favorites: RecentItem[];
  prefs: Prefs;
}

export interface ProbeResult {
  isArchive: boolean;
  format: string | null;
  formatLabel: string | null;
  isSplit: boolean;
}

export interface StatInfo {
  path: string;
  name: string;
  isDir: boolean;
  size: number;
  exists: boolean;
}

export interface AppInfo {
  version: string;
  arch: string;
  os: string;
}

export interface ExtractRequest {
  path: string;
  dest: string;
  selected: string[];
  password?: string | null;
  policy?: string;
}

export interface CompressRequest {
  sources: string[];
  dest: string;
  format: string;
  level: number;
  method?: string | null;
  password?: string | null;
  encryptNames?: boolean;
  splitSize?: number | null;
  comment?: string | null;
}

export interface AddRequest {
  archive: string;
  sources: string[];
  password?: string | null;
  level: number;
  method?: string | null;
}

export const api = {
  listArchive: (path: string, password?: string | null) =>
    invoke<ArchiveListing>('list_archive', { req: { path, password: password ?? null } }),
  previewEntry: (path: string, entry: string, password?: string | null) =>
    invoke<PreviewResult>('preview_entry', { req: { path, entry, password: password ?? null } }),
  deleteEntries: (path: string, entries: string[], password?: string | null) =>
    invoke<ArchiveListing>('delete_entries', { req: { path, password: password ?? null }, entries }),
  startExtract: (req: ExtractRequest) => invoke<{ jobId: string }>('start_extract', { req }),
  startTest: (path: string, password?: string | null) =>
    invoke<{ jobId: string }>('start_test', { req: { path, password: password ?? null } }),
  startCompress: (req: CompressRequest) => invoke<{ jobId: string }>('start_compress', { req }),
  startAdd: (req: AddRequest) => invoke<{ jobId: string }>('start_add', { req }),
  startDragOut: (archive: string, entries: string[], password?: string | null) =>
    invoke<number>('start_drag_out', { req: { archive, entries, password: password ?? null } }),
  cancelJob: (jobId: string) => invoke<void>('cancel_job', { req: { jobId } }),
  probePath: (path: string) => invoke<ProbeResult>('probe_path', { req: { path } }),
  statPaths: (paths: string[]) => invoke<StatInfo[]>('stat_paths', { req: { paths } }),
  revealItem: (path: string) => invoke<void>('reveal_item', { req: { path } }),
  openPath: (path: string) => invoke<void>('open_path', { req: { path } }),
  loadLibrary: () => invoke<Library>('load_library'),
  saveLibrary: (lib: Library) => invoke<void>('save_library', { req: lib }),
  savePrefs: (prefs: Prefs) => invoke<void>('save_prefs', { prefs }),
  openSettingsWindow: () => invoke<void>('open_settings_window'),
  registerFileAssociations: () => invoke<string>('register_file_associations'),
  installFinderQuickAction: () => invoke<string>('install_finder_quick_action'),
  getFormats: () => invoke<FormatInfo[]>('get_formats'),
  appInfo: () => invoke<AppInfo>('app_info'),
};

export function onJobProgress(cb: (p: ProgressUpdate) => void): Promise<UnlistenFn> {
  return listen<ProgressUpdate>('job-progress', (e) => cb(e.payload));
}

export function onJobDone(cb: (p: { jobId: string; kind: string; result: any }) => void): Promise<UnlistenFn> {
  return listen('job-done', (e) => cb(e.payload as any));
}

export function onJobError(cb: (p: { jobId: string; kind: string; code: string; message: string }) => void): Promise<UnlistenFn> {
  return listen('job-error', (e) => cb(e.payload as any));
}

export function onOpenArchives(cb: (paths: string[]) => void): Promise<UnlistenFn> {
  return listen<string[]>('open-archives', (e) => cb(e.payload));
}

export async function onFileDrop(cb: (paths: string[]) => void, onHover: (hovering: boolean, paths: string[]) => void): Promise<UnlistenFn> {
  return getCurrentWebview().onDragDropEvent((event) => {
    const p = event.payload as any;
    if (p.type === 'over' || p.type === 'enter') {
      onHover(true, (p.paths ?? []) as string[]);
    } else if (p.type === 'drop') {
      onHover(false, (p.paths ?? []) as string[]);
      cb((p.paths ?? []) as string[]);
    } else {
      onHover(false, []);
    }
  });
}

export const openDialog = async (options: any): Promise<string[] | string | null> => {
  const { open } = await import('@tauri-apps/plugin-dialog');
  return (await open(options)) as any;
};

export const saveDialog = async (options: any): Promise<string | null> => {
  const { save } = await import('@tauri-apps/plugin-dialog');
  return (await save(options)) as any;
};

// ---------- formatting / path helpers ----------

export function basename(p: string): string {
  const trimmed = p.replace(/\/+$/, '');
  const idx = trimmed.lastIndexOf('/');
  return idx >= 0 ? trimmed.slice(idx + 1) : trimmed;
}

export function dirname(p: string): string {
  const trimmed = p.replace(/\/+$/, '');
  const idx = trimmed.lastIndexOf('/');
  if (idx < 0) return '.';
  if (idx === 0) return '/';
  return trimmed.slice(0, idx);
}

export function joinPath(dir: string, name: string): string {
  if (!dir || dir === '.') return name;
  if (dir === '/') return '/' + name.replace(/^\/+/, '');
  return dir.replace(/\/+$/, '') + '/' + name;
}

const ARCHIVE_SUFFIXES = [
  '.tar.gz', '.tar.bz2', '.tar.xz', '.tar.zst', '.tar.zstd',
  '.tgz', '.tbz2', '.tbz', '.txz', '.tzst',
  '.zipx', '.zip', '.jar', '.7z', '.rar', '.tar', '.gz', '.bz2', '.xz', '.zst', '.zstd',
];

export function stripArchiveExt(name: string): string {
  let n = name;
  if (n.toLowerCase().endsWith('.001')) {
    n = n.slice(0, -4);
  }
  const lower = n.toLowerCase();
  for (const s of ARCHIVE_SUFFIXES) {
    if (lower.endsWith(s) && lower.length > s.length) {
      return n.slice(0, n.length - s.length);
    }
  }
  return n;
}

export function extOf(name: string): string {
  const idx = name.lastIndexOf('.');
  if (idx <= 0) return '';
  return name.slice(idx + 1).toLowerCase();
}

export function fmtSize(bytes: number, opts: { unknown?: boolean } = {}): string {
  if (opts.unknown) return '—';
  if (!isFinite(bytes) || bytes < 0) return '—';
  if (bytes < 1024) return `${Math.round(bytes)} B`;
  const units = ['KB', 'MB', 'GB', 'TB'];
  let v = bytes / 1024;
  let i = 0;
  while (v >= 1024 && i < units.length - 1) {
    v /= 1024;
    i++;
  }
  const digits = v >= 100 ? 0 : v >= 10 ? 1 : 2;
  return `${v.toFixed(digits)} ${units[i]}`;
}

export function fmtSizeShort(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  const units = ['KB', 'MB', 'GB', 'TB'];
  let v = bytes / 1024;
  let i = 0;
  while (v >= 1024 && i < units.length - 1) {
    v /= 1024;
    i++;
  }
  return `${v >= 10 ? v.toFixed(0) : v.toFixed(1)} ${units[i]}`;
}

export function fmtDate(ms: number | null | undefined): string {
  if (!ms) return '—';
  const d = new Date(ms);
  if (isNaN(d.getTime())) return '—';
  const pad = (n: number) => String(n).padStart(2, '0');
  return `${d.getFullYear()}/${pad(d.getMonth() + 1)}/${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

export function fmtRelative(ms: number): string {
  if (!ms) return '';
  const diff = Date.now() - ms;
  if (diff < 60_000) return '刚刚';
  if (diff < 3_600_000) return `${Math.floor(diff / 60_000)} 分钟前`;
  if (diff < 86_400_000) return `${Math.floor(diff / 3_600_000)} 小时前`;
  if (diff < 7 * 86_400_000) return `${Math.floor(diff / 86_400_000)} 天前`;
  const d = new Date(ms);
  return `${d.getMonth() + 1}/${d.getDate()}`;
}

export function fmtDuration(sec: number | null | undefined): string {
  if (sec === null || sec === undefined || !isFinite(sec) || sec < 0) return '—';
  if (sec < 1) return '< 1 秒';
  if (sec < 60) return `${Math.ceil(sec)} 秒`;
  const m = Math.floor(sec / 60);
  const s = Math.round(sec % 60);
  if (m >= 60) {
    const h = Math.floor(m / 60);
    return `${h} 小时 ${m % 60} 分`;
  }
  return `${m} 分 ${s} 秒`;
}

export function fmtElapsed(ms: number): string {
  if (ms < 1000) return `${Math.max(1, Math.round(ms))} 毫秒`;
  if (ms < 60_000) return `${(ms / 1000).toFixed(ms < 10_000 ? 1 : 0)} 秒`;
  return fmtDuration(ms / 1000);
}

export function fmtPercent(ratio: number): string {
  if (!isFinite(ratio) || ratio <= 0) return '—';
  const p = ratio * 100;
  if (p < 1 && p > 0) return '<1%';
  return `${Math.round(p)}%`;
}

export function savingsText(ratio: number): { text: string; kind: 'good' | 'bad' | 'neutral' } {
  if (!isFinite(ratio) || ratio <= 0) return { text: '—', kind: 'neutral' };
  const saved = Math.round((1 - ratio) * 100);
  if (saved > 0) return { text: `节省 ${saved}%`, kind: 'good' };
  if (saved < 0) return { text: `增大 ${Math.abs(saved)}%`, kind: 'bad' };
  return { text: '大小不变', kind: 'neutral' };
}

export const FORMAT_COLORS: Record<string, { bg: string; fg: string; short: string }> = {
  zip: { bg: '#FDEBDD', fg: '#C25E1C', short: 'ZIP' },
  '7z': { bg: '#EAE8FE', fg: '#5B4BD6', short: '7Z' },
  rar: { bg: '#FBE8F1', fg: '#B23A78', short: 'RAR' },
  tar: { bg: '#FBF1D8', fg: '#9A6A12', short: 'TAR' },
  'tar.gz': { bg: '#FBF1D8', fg: '#9A6A12', short: 'TGZ' },
  'tar.bz2': { bg: '#FBF1D8', fg: '#9A6A12', short: 'TBZ' },
  'tar.xz': { bg: '#FBF1D8', fg: '#9A6A12', short: 'TXZ' },
  'tar.zst': { bg: '#FBF1D8', fg: '#9A6A12', short: 'TZS' },
  gz: { bg: '#E5F1FD', fg: '#2B6CB8', short: 'GZ' },
  bz2: { bg: '#FDE7E4', fg: '#B5483A', short: 'BZ2' },
  xz: { bg: '#EEEAFB', fg: '#6750B8', short: 'XZ' },
  zst: { bg: '#FBF0D5', fg: '#8A6512', short: 'ZST' },
  gzip: { bg: '#E5F1FD', fg: '#2B6CB8', short: 'GZ' },
  bzip2: { bg: '#FDE7E4', fg: '#B5483A', short: 'BZ2' },
  zstd: { bg: '#FBF0D5', fg: '#8A6512', short: 'ZST' },
};

export const CREATE_FORMATS: { key: string; label: string; hint: string; icon: string }[] = [
  { key: 'zip', label: 'ZIP', hint: '通用 · 加密', icon: '🗜️' },
  { key: '7z', label: '7Z', hint: '高压缩比', icon: '📦' },
  { key: 'tar.gz', label: 'TAR.GZ', hint: 'Linux 常用', icon: '🐧' },
  { key: 'tar.zst', label: 'TAR.ZST', hint: '极速归档', icon: '⚡' },
  { key: 'tar.xz', label: 'TAR.XZ', hint: '高压缩比', icon: '🗜️' },
  { key: 'tar.bz2', label: 'TAR.BZ2', hint: '经典归档', icon: '📚' },
  { key: 'tar', label: 'TAR', hint: '仅打包', icon: '📁' },
  { key: 'gz', label: 'GZ', hint: '单文件', icon: '📄' },
  { key: 'bz2', label: 'BZ2', hint: '单文件', icon: '📄' },
  { key: 'xz', label: 'XZ', hint: '单文件', icon: '📄' },
  { key: 'zst', label: 'ZST', hint: '单文件', icon: '📄' },
  { key: 'rar', label: 'RAR', hint: '仅解压', icon: '🔒' },
];

export const LEVEL_OPTIONS = [
  { level: 0, label: '存储', hint: '仅打包，不压缩' },
  { level: 1, label: '最快', hint: '速度优先，体积较大' },
  { level: 3, label: '较快', hint: '轻度压缩，响应迅速' },
  { level: 5, label: '标准', hint: '速度与体积平衡（推荐）' },
  { level: 7, label: '较高', hint: '更小的体积，稍慢' },
  { level: 9, label: '极限', hint: '最小体积，耗时最长' },
];

export const ZIP_METHODS = [
  { key: 'deflate', label: 'Deflate', hint: '兼容性最佳（推荐）' },
  { key: 'zstd', label: 'Zstandard', hint: '压缩快、体积小，需新版解压工具' },
  { key: 'bzip2', label: 'BZip2', hint: '压缩率较高，速度较慢' },
  { key: 'store', label: '仅存储', hint: '不压缩，适合已压缩的文件' },
];

export const SPLIT_OPTIONS: { value: string; label: string }[] = [
  { value: '0', label: '不分卷' },
  { value: String(10 * 1024 * 1024), label: '10 MB' },
  { value: String(50 * 1024 * 1024), label: '50 MB' },
  { value: String(100 * 1024 * 1024), label: '100 MB' },
  { value: String(500 * 1024 * 1024), label: '500 MB' },
  { value: String(1024 * 1024 * 1024), label: '1 GB' },
  { value: 'custom', label: '自定义…' },
];
