const P: Record<string, string> = {
  folder: '<path d="M3.5 8V6.6a2.1 2.1 0 0 1 2.1-2.1h3.9l2.1 2.2h6.8a2.1 2.1 0 0 1 2.1 2.1v8.6a2.1 2.1 0 0 1-2.1 2.1H5.6a2.1 2.1 0 0 1-2.1-2.1z"/>',
  folderOpen: '<path d="M3.5 8V6.6a2.1 2.1 0 0 1 2.1-2.1h3.9l2.1 2.2h6.8a2.1 2.1 0 0 1 2.1 2.1v1.4"/><path d="M4.4 10.2h16a1.4 1.4 0 0 1 1.35 1.8l-1.75 6.2a2 2 0 0 1-1.93 1.5H5.5a2.1 2.1 0 0 1-2.1-2.1v-7.4z"/>',
  plus: '<path d="M12 5v14M5 12h14"/>',
  close: '<path d="M6 6l12 12M18 6 6 18"/>',
  extract: '<path d="M12 3.5v10.8"/><path d="m7.8 10.4 4.2 4.2 4.2-4.2"/><path d="M4.5 16.5v2a2.2 2.2 0 0 0 2.2 2.2h10.6a2.2 2.2 0 0 0 2.2-2.2v-2"/>',
  archive: '<rect x="3.5" y="4" width="17" height="4.6" rx="1.6"/><path d="M5.2 8.6V18a2.1 2.1 0 0 0 2.1 2.1h9.4a2.1 2.1 0 0 0 2.1-2.1V8.6"/><path d="M10 12.6h4"/>',
  add: '<rect x="3.5" y="3.5" width="17" height="17" rx="4.2"/><path d="M12 8.2v7.6M8.2 12h7.6"/>',
  more: '<circle cx="5.2" cy="12" r="1.55" fill="currentColor" stroke="none"/><circle cx="12" cy="12" r="1.55" fill="currentColor" stroke="none"/><circle cx="18.8" cy="12" r="1.55" fill="currentColor" stroke="none"/>',
  back: '<path d="M14.5 5.5 8 12l6.5 6.5"/>',
  up: '<path d="M12 19V5.5"/><path d="m6.2 11.3 5.8-5.8 5.8 5.8"/>',
  search: '<circle cx="10.8" cy="10.8" r="6.3"/><path d="m15.6 15.6 4.4 4.4"/>',
  chevronRight: '<path d="m9.2 5.8 6.2 6.2-6.2 6.2"/>',
  chevronDown: '<path d="m5.8 9.2 6.2 6.2 6.2-6.2"/>',
  chevronUp: '<path d="m5.8 14.8 6.2-6.2 6.2 6.2"/>',
  caretDown: '<path d="m7 10 5 5 5-5"/>',
  star: '<path d="m12 3.6 2.6 5.3 5.9.9-4.3 4.2 1 5.9-5.2-2.8-5.2 2.8 1-5.9L3.5 9.8l5.9-.9z"/>',
  starFill: '<path d="m12 3.6 2.6 5.3 5.9.9-4.3 4.2 1 5.9-5.2-2.8-5.2 2.8 1-5.9L3.5 9.8l5.9-.9z" fill="currentColor"/>',
  clock: '<circle cx="12" cy="12" r="8.3"/><path d="M12 7.2v5.2l3.4 2"/>',
  settings: '<path d="M4 7.2h8.2M17.3 7.2H20M4 16.8h2.7M11.8 16.8H20"/><circle cx="14.6" cy="7.2" r="2.3"/><circle cx="9.3" cy="16.8" r="2.3"/>',
  lock: '<rect x="5" y="10.4" width="14" height="9.8" rx="2.7"/><path d="M8 10.4V8a4 4 0 0 1 8 0v2.4"/><circle cx="12" cy="15.2" r="1.25" fill="currentColor" stroke="none"/>',
  key: '<circle cx="8" cy="15.2" r="4.2"/><path d="m11 12.2 8.2-8.2M15.2 8l2.6 2.6M12.8 10.4l2.2 2.2"/>',
  eye: '<path d="M2.6 12S6.1 6 12 6s9.4 6 9.4 6-3.5 6-9.4 6-9.4-6-9.4-6z"/><circle cx="12" cy="12" r="2.6"/>',
  eyeOff: '<path d="M4.2 4.2 19.8 19.8"/><path d="M9.9 5.4A10.4 10.4 0 0 1 12 5.2c5.9 0 9.4 6 9.4 6a16.4 16.4 0 0 1-2.7 3.4M6.3 7.7A16 16 0 0 0 2.6 12s3.5 6 9.4 6c1.5 0 2.8-.4 4-1"/><path d="M10.3 10.3a2.6 2.6 0 0 0 3.5 3.5"/>',
  check: '<path d="m5 12.6 4.4 4.4L19 7.2"/>',
  checkCircle: '<circle cx="12" cy="12" r="8.6"/><path d="m8.2 12.3 2.6 2.6 5-5.2"/>',
  alert: '<path d="M12 4.2 21 19.6H3z"/><path d="M12 9.4v4.6"/><circle cx="12" cy="16.8" r=".95" fill="currentColor" stroke="none"/>',
  trash: '<path d="M4.5 7h15M9.5 7V5.2a1.2 1.2 0 0 1 1.2-1.2h2.6a1.2 1.2 0 0 1 1.2 1.2V7M6.8 7l.9 11.5a2 2 0 0 0 2 1.8h4.6a2 2 0 0 0 2-1.8L17.2 7M10 11v5.5M14 11v5.5"/>',
  info: '<circle cx="12" cy="12" r="8.6"/><path d="M12 11v5.2"/><circle cx="12" cy="7.9" r="1" fill="currentColor" stroke="none"/>',
  shield: '<path d="M12 3.2 19 6v5.4c0 4.4-2.8 7.6-7 9.4-4.2-1.8-7-5-7-9.4V6z"/><path d="m8.8 12 2.2 2.2 4.2-4.4"/>',
  external: '<path d="M13.5 5H19v5.5"/><path d="M19 5 11 13"/><path d="M9.5 5.5H7a2 2 0 0 0-2 2v9.5a2 2 0 0 0 2 2h9.5a2 2 0 0 0 2-2V15"/>',
  home: '<path d="m3.5 11 8.5-7 8.5 7"/><path d="M5.5 9.5V19a1.5 1.5 0 0 0 1.5 1.5h10a1.5 1.5 0 0 0 1.5-1.5V9.5"/><path d="M10 20.5v-5h4v5"/>',
  refresh: '<path d="M19.5 12a7.5 7.5 0 1 1-2.2-5.3"/><path d="M19.8 4.8v3.7h-3.7"/>',
  copy: '<rect x="8.5" y="8.5" width="11" height="11" rx="2.5"/><path d="M15.5 8.5V6.8a2.3 2.3 0 0 0-2.3-2.3H6.8a2.3 2.3 0 0 0-2.3 2.3v6.4a2.3 2.3 0 0 0 2.3 2.3h1.7"/>',
  file: '<path d="M6.5 3.5h6.8l4.7 4.7v10.3a2 2 0 0 1-2 2h-9.5a2 2 0 0 1-2-2v-13a2 2 0 0 1 2-2z"/><path d="M13.2 3.7v4.8h4.7"/>',
  fileText: '<path d="M6.5 3.5h6.8l4.7 4.7v10.3a2 2 0 0 1-2 2h-9.5a2 2 0 0 1-2-2v-13a2 2 0 0 1 2-2z"/><path d="M13.2 3.7v4.8h4.7M8.8 13h6.4M8.8 16.2h4.4"/>',
  fileCode: '<path d="M6.5 3.5h6.8l4.7 4.7v10.3a2 2 0 0 1-2 2h-9.5a2 2 0 0 1-2-2v-13a2 2 0 0 1 2-2z"/><path d="M13.2 3.7v4.8h4.7M10.2 12.4l-2 2.2 2 2.2M13.8 12.4l2 2.2-2 2.2"/>',
  fileImage: '<path d="M6.5 3.5h6.8l4.7 4.7v10.3a2 2 0 0 1-2 2h-9.5a2 2 0 0 1-2-2v-13a2 2 0 0 1 2-2z"/><path d="M13.2 3.7v4.8h4.7"/><circle cx="9.4" cy="12.4" r="1.2"/><path d="m7.6 18 2.8-3 1.9 1.9 1.5-1.5 2.6 2.6"/>',
  fileArchive: '<path d="M6.5 3.5h6.8l4.7 4.7v10.3a2 2 0 0 1-2 2h-9.5a2 2 0 0 1-2-2v-13a2 2 0 0 1 2-2z"/><path d="M13.2 3.7v4.8h4.7M11.2 10.5h1.6M11.2 13h1.6M11.2 15.5h1.6"/>',
  fileAudio: '<path d="M6.5 3.5h6.8l4.7 4.7v10.3a2 2 0 0 1-2 2h-9.5a2 2 0 0 1-2-2v-13a2 2 0 0 1 2-2z"/><path d="M13.2 3.7v4.8h4.7"/><path d="M13.4 12.2v3.6a1.5 1.5 0 1 1-1.2-1.45"/><circle cx="12.2" cy="15.8" r="1.5"/>',
  fileVideo: '<path d="M6.5 3.5h6.8l4.7 4.7v10.3a2 2 0 0 1-2 2h-9.5a2 2 0 0 1-2-2v-13a2 2 0 0 1 2-2z"/><path d="M13.2 3.7v4.8h4.7"/><path d="m10 12.4 4.2 2.4-4.2 2.4z"/>',
  sparkles: '<path d="m12 3 1.6 4.6L18 9.2l-4.4 1.6L12 15.4l-1.6-4.6L6 9.2l4.4-1.6z"/><path d="m18.5 14.5.8 2 2 .8-2 .8-.8 2-.8-2-2-.8 2-.8z"/>',
  zap: '<path d="M13 2.8 4.8 13.4h5.8l-.8 7.8 8.4-10.8h-6z"/>',
  cpu: '<rect x="7" y="7" width="10" height="10" rx="2.2"/><rect x="10" y="10" width="4" height="4" rx="1"/><path d="M9.5 3.5V7M14.5 3.5V7M9.5 17v3.5M14.5 17v3.5M3.5 9.5H7M3.5 14.5H7M17 9.5h3.5M17 14.5h3.5"/>',
  arrowRight: '<path d="M4.5 12h14"/><path d="m13 6.5 5.5 5.5-5.5 5.5"/>',
  layers: '<path d="m12 3 9 5-9 5-9-5z"/><path d="m3 12 9 5 9-5"/><path d="m3 16 9 5 9-5"/>',
  dot: '<circle cx="12" cy="12" r="2.2" fill="currentColor" stroke="none"/>',
  sidebar: '<rect x="3.5" y="4" width="17" height="16" rx="3"/><path d="M9.5 4v16"/>',
  filePlus: '<path d="M6.5 3.5h6.8l4.7 4.7v10.3a2 2 0 0 1-2 2h-9.5a2 2 0 0 1-2-2v-13a2 2 0 0 1 2-2z"/><path d="M13.2 3.7v4.8h4.7M11.5 12.5v5M9 15h5"/>',
  folderPlus: '<path d="M3.5 8V6.6a2.1 2.1 0 0 1 2.1-2.1h3.9l2.1 2.2h6.8a2.1 2.1 0 0 1 2.1 2.1v8.6a2.1 2.1 0 0 1-2.1 2.1H5.6a2.1 2.1 0 0 1-2.1-2.1z"/><path d="M12 11v5M9.5 13.5h5"/>',
  link: '<path d="M10.2 13.8a4 4 0 0 0 5.7 0l2.8-2.8a4 4 0 1 0-5.7-5.7l-1.2 1.2"/><path d="M13.8 10.2a4 4 0 0 0-5.7 0l-2.8 2.8a4 4 0 1 0 5.7 5.7l1.2-1.2"/>',
  grip: '<circle cx="9" cy="6" r="1.3" fill="currentColor" stroke="none"/><circle cx="15" cy="6" r="1.3" fill="currentColor" stroke="none"/><circle cx="9" cy="12" r="1.3" fill="currentColor" stroke="none"/><circle cx="15" cy="12" r="1.3" fill="currentColor" stroke="none"/><circle cx="9" cy="18" r="1.3" fill="currentColor" stroke="none"/><circle cx="15" cy="18" r="1.3" fill="currentColor" stroke="none"/>',
};

export function icon(name: string, size = 18, cls = ''): string {
  const body = P[name] ?? P.file;
  return `<svg class="ico ${cls}" width="${size}" height="${size}" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${body}</svg>`;
}

const FILE_KINDS: Record<string, string[]> = {
  image: ['png', 'jpg', 'jpeg', 'gif', 'webp', 'bmp', 'svg', 'ico', 'tif', 'tiff', 'heic', 'heif', 'avif', 'psd', 'ai', 'raw', 'cr2', 'nef'],
  archive: ['zip', 'zipx', '7z', 'rar', 'tar', 'gz', 'tgz', 'bz2', 'tbz2', 'xz', 'txz', 'zst', 'tzst', 'jar', 'war', 'iso', 'dmg', 'pkg', 'xip', 'lz4', 'lz', 'cab', 'alz'],
  code: ['rs', 'py', 'js', 'mjs', 'cjs', 'ts', 'tsx', 'jsx', 'html', 'htm', 'css', 'scss', 'less', 'sh', 'zsh', 'bash', 'c', 'h', 'cpp', 'hpp', 'cc', 'go', 'java', 'kt', 'kts', 'swift', 'm', 'mm', 'rb', 'php', 'pl', 'lua', 'r', 'sql', 'vue', 'svelte', 'json', 'jsonc', 'xml', 'yaml', 'yml', 'toml', 'ini', 'cfg', 'conf', 'gradle', 'properties', 'dockerfile', 'makefile', 'lock', 'diff', 'patch'],
  text: ['txt', 'md', 'markdown', 'log', 'csv', 'tsv', 'nfo', 'srt', 'vtt', 'rtf'],
  pdf: ['pdf'],
  audio: ['mp3', 'wav', 'flac', 'aac', 'm4a', 'ogg', 'opus', 'wma', 'aiff', 'ape'],
  video: ['mp4', 'mov', 'mkv', 'avi', 'wmv', 'flv', 'webm', 'm4v', 'mpg', 'mpeg', 'ts', '3gp', 'rmvb'],
  disk: ['iso', 'dmg', 'img', 'vhd', 'vhdx', 'vmdk', 'bin', 'apk', 'exe', 'msi', 'deb', 'rpm'],
};

export function fileIconSpec(name: string, isDir: boolean): { icon: string; color: string; bg: string } {
  if (isDir) return { icon: 'folder', color: '#d9911f', bg: 'rgba(217,145,31,.12)' };
  const ext = name.includes('.') ? name.slice(name.lastIndexOf('.') + 1).toLowerCase() : '';
  for (const [kind, exts] of Object.entries(FILE_KINDS)) {
    if (!exts.includes(ext)) continue;
    switch (kind) {
      case 'image': return { icon: 'fileImage', color: '#0b8fa3', bg: 'rgba(11,143,163,.12)' };
      case 'archive': return { icon: 'fileArchive', color: '#6b56c9', bg: 'rgba(107,86,201,.12)' };
      case 'code': return { icon: 'fileCode', color: '#2a6fdb', bg: 'rgba(42,111,219,.12)' };
      case 'text': return { icon: 'fileText', color: '#3b7d6e', bg: 'rgba(59,125,110,.12)' };
      case 'pdf': return { icon: 'fileText', color: '#d2474e', bg: 'rgba(210,71,78,.12)' };
      case 'audio': return { icon: 'fileAudio', color: '#b3541e', bg: 'rgba(179,84,30,.12)' };
      case 'video': return { icon: 'fileVideo', color: '#b83b7d', bg: 'rgba(184,59,125,.12)' };
      case 'disk': return { icon: 'layers', color: '#5d6f7a', bg: 'rgba(93,111,122,.12)' };
    }
  }
  return { icon: 'file', color: '#6b7e88', bg: 'rgba(107,126,136,.10)' };
}

/** Fill every `[data-ico]` placeholder inside `root` with its SVG icon. */
export function hydrateIcons(root: ParentNode = document): void {
  root.querySelectorAll<HTMLElement>('[data-ico]').forEach((node) => {
    const name = node.dataset.ico ?? 'file';
    const size = Number(node.dataset.size ?? 18);
    const color = node.dataset.color;
    node.innerHTML = icon(name, Number.isFinite(size) ? size : 18);
    if (color) node.style.color = color;
    node.removeAttribute('data-ico');
    node.removeAttribute('data-size');
    node.removeAttribute('data-color');
  });
}
