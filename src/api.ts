import { convertFileSrc, invoke } from '@tauri-apps/api/core';

export type Entry = { path: string; name: string; size: number; modified: number };
/** `base`: where the webview can load this folder's files fastest (WebView2 folder mapping), if available. */
export type Folder = { folder: string; files: Entry[]; index: number; base?: string | null };
export type Info = { size: number; modified: number; created: number; exif: Array<[string, string]> };
export type Saved = { size: number; modified: number; lossless: boolean };

export const ext = (p: string) => (p.match(/\.([^.\\/]+)$/)?.[1] ?? '').toLowerCase();
export const baseName = (p: string) => p.split(/[\\/]/).pop() ?? p;
export const dirName = (p: string) => p.replace(/[\\/][^\\/]*$/, '');

const UNSUPPORTED = new Set(['heic', 'heif', 'cr2', 'cr3', 'nef', 'arw', 'dng', 'orf', 'rw2', 'raf']);
export const canView = (p: string) => !UNSUPPORTED.has(ext(p));
const JPEG = new Set(['jpg', 'jpeg', 'jfif', 'jpe']);
export const isJpeg = (p: string) => JPEG.has(ext(p));
/** Formats whose pixels Gazou can rotate, edit and save. */
export const canEdit = (p: string) => ['jpg', 'jpeg', 'jfif', 'jpe', 'png', 'webp', 'bmp', 'dib', 'tif', 'tiff'].includes(ext(p));
export const canRotateOnDisk = (p: string) => canEdit(p);

/** URL for the webview, cache-busted by modified time so a rotated file reloads. */
// The open folder's fast address (see src-tauri/src/folderhost.rs). Other files use the asset protocol.
let served: { dir: string; base: string } | null = null;
// "C:\" and "C:" are the same folder (a drive root), so compare without trailing separators.
const dirKey = (d: string) => d.replace(/[\\/]+$/, '').toLowerCase();
export const serveFolder = (f: Folder) => { served = f.base ? { dir: dirKey(f.folder), base: f.base } : null; };
// public/early.js builds the same URL for the launch image, so keep the two in step.
export const fileUrl = (path: string, version: number) =>
  (served && dirKey(dirName(path)) === served.dir ? served.base + encodeURIComponent(baseName(path)) : convertFileSrc(path)) + `?v=${version}`;

export const api = {
  launchPath: () => invoke<string | null>('launch_path'),
  listFolder: (path: string) => invoke<Folder>('list_folder', { path }),
  fileInfo: (path: string) => invoke<Info>('file_info', { path }),
  thumbnail: (path: string) => invoke<string>('thumbnail', { path }),
  viewable: (path: string) => invoke<string>('viewable', { path }),
  rotateFile: (path: string, turns: number) => invoke<Saved>('rotate_file', { path, turns }),
  saveImage: (path: string, bytes: Uint8Array) => invoke<Saved>('save_image', bytes, { headers: { path: encodeURIComponent(path) } }),
  deleteToTrash: (path: string) => invoke<void>('delete_to_trash', { path }),
  restoreFromTrash: (path: string) => invoke<void>('restore_from_trash', { path }),
  deletePermanently: (path: string) => invoke<void>('delete_permanently', { path }),
  copyImage: (path: string) => invoke<void>('copy_image', { path }),
  copyText: (text: string) => invoke<void>('copy_text', { text }),
  showInFolder: (path: string) => invoke<void>('show_in_folder', { path }),
  openWith: (path: string) => invoke<void>('open_with', { path }),
  setWallpaper: (path: string) => invoke<void>('set_wallpaper', { path }),
  checkUpdate: () => invoke<UpdateInfo>('check_update'),
  downloadUpdate: (url: string, name: string) => invoke<string>('download_update', { url, name }),
  installUpdate: (path: string) => invoke<void>('install_update', { path }),
  openRepoPage: (url: string) => invoke<void>('open_repo_page', { url }),
  defaultStatus: () => invoke<DefaultStatus>('default_status'),
  openDefaultApps: () => invoke<void>('open_default_apps'),
  /** Shows the window as it should open (remembered, maximized or fullscreen). True if fullscreen. */
  showMain: () => invoke<boolean>('show_main'),
  windowMode: () => invoke<WindowMode>('window_mode'),
  setWindowMode: (mode: WindowMode) => invoke<void>('set_window_mode', { mode }),
};

export type WindowMode = 'last' | 'maximized' | 'fullscreen';

export type DefaultStatus = {
  /** Gazou Setup registered Gazou with Windows (so it can be picked in Default apps). */
  registered: boolean;
  types: Array<{ label: string; exts: string[]; gazou: boolean }>;
};

export type UpdateInfo = {
  current: string;
  /** null when the repo has no releases yet */
  latest: string | null;
  newer: boolean;
  notes: string;
  page: string;
  published: string | null;
  asset: { name: string; url: string; size: number } | null;
};

export const errText = (e: unknown) => (typeof e === 'string' ? e : e instanceof Error ? e.message : 'Something went wrong.');

export function formatBytes(n: number) {
  if (n < 1024) return `${n} B`;
  if (n < 1024 * 1024) return `${Math.round(n / 1024)} KB`;
  return `${(n / 1024 / 1024).toFixed(1)} MB`;
}
export function formatDate(ms: number) {
  if (!ms) return '';
  const d = new Date(ms);
  const p = (x: number) => String(x).padStart(2, '0');
  return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())} ${p(d.getHours())}:${p(d.getMinutes())}`;
}
