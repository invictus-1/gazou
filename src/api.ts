import { convertFileSrc, invoke } from '@tauri-apps/api/core';
import { language, num, t } from './words';

export type Entry = { path: string; name: string; size: number; modified: number; stamp: string };
/** `base`: where the webview can load this folder's files fastest (WebView2 folder mapping), if available. */
export type Folder = { folder: string; files: Entry[]; index: number; base?: string | null };
export type Info = { size: number; modified: number; created: number; exif: Array<[string, string]> };
export type Saved = { size: number; modified: number; lossless: boolean; stamp: string };

export const ext = (p: string) => (p.match(/\.([^.\\/]+)$/)?.[1] ?? '').toLowerCase();
export const baseName = (p: string) => p.split(/[\\/]/).pop() ?? p;
/** The folder a file is in. A drive itself keeps its \: "E:" alone isn't a folder. */
export const dirName = (p: string) => p.replace(/[\\/][^\\/]*$/, '').replace(/^[a-z]:$/i, '$&\\');
export const inDir = (dir: string, name: string) => `${dir.replace(/[\\/]+$/, '')}\\${name}`;

export const RAW = ['cr2', 'cr3', 'nef', 'arw', 'dng', 'orf', 'rw2', 'raf'];
/** Formats the webview can't draw: Gazou converts them once (TIFF, HEIC, camera RAW). */
const CONVERTED = new Set(['tif', 'tiff', 'heic', 'heif', ...RAW]);
export const needsConvert = (p: string) => CONVERTED.has(ext(p));
export const canView = (_p: string) => true;
const JPEG = new Set(['jpg', 'jpeg', 'jfif', 'jpe']);
export const isJpeg = (p: string) => JPEG.has(ext(p));
/** Formats whose pixels Gazou can write back to the same file (rotate on disk, Save). */
export const canRotateOnDisk = (p: string) => ['jpg', 'jpeg', 'jfif', 'jpe', 'png', 'webp', 'bmp', 'dib', 'tif', 'tiff'].includes(ext(p));
/** Formats Gazou can edit: those, plus photos it converts (saved as a new JPEG with Save as). */
export const canEdit = (p: string) => canRotateOnDisk(p) || ['heic', 'heif', 'avif', ...RAW].includes(ext(p));

/** URL for the webview, cache-busted by modified time so a rotated file reloads. */
// The open folder's fast address (see src-tauri/src/folderhost.rs). Other files use the asset protocol.
let served: { dir: string; base: string } | null = null;
// "C:\" and "C:" are the same folder (a drive root), so compare without trailing separators.
const dirKey = (d: string) => d.replace(/[\\/]+$/, '').toLowerCase();
export const serveFolder = (f: Folder) => { served = f.base ? { dir: dirKey(f.folder), base: f.base } : null; };
// public/early.js builds the same URL for the launch image, so keep the two in step.
export const fileUrl = (path: string, version: number) =>
  (served && dirKey(dirName(path)) === served.dir ? served.base + encodeURIComponent(baseName(path)) : convertFileSrc(path)) + `?v=${version}`;
/** The URL the webview shows for a file, converting it first if it must (TIFF, HEIC, RAW). */
export const viewUrl = async (e: Entry): Promise<string> =>
  (needsConvert(e.path) ? `${convertFileSrc(await api.viewable(e.path))}?v=${e.modified}` : fileUrl(e.path, e.modified));

export type SortBy = 'windows' | 'name' | 'taken' | 'modified' | 'size' | 'type';
export type Sort = { by: SortBy; desc: boolean };
export type Rating = { flag: 0 | 1 | 2; stars: number };
/** A file with picks and stars that was damaged and kept aside. */
export type Damaged = { path: string; written: number };
/** A folder's picks and stars by lower-cased file name, and every damaged file there is. */
export type Marks = { marks: Record<string, Rating>; damaged: Damaged[] };
export type Keep = 'all' | 'nolocation' | 'none';

export const api = {
  launchPath: () => invoke<string | null>('launch_path'),
  /** Started with --settings (the Seikatsu hub's Settings button). */
  wantsSettings: () => invoke<boolean>('wants_settings'),
  listFolder: (path: string, sort?: Sort) => invoke<Folder>('list_folder', { path, sort }),
  fileInfo: (path: string) => invoke<Info>('file_info', { path }),
  thumbnail: (path: string) => invoke<string>('thumbnail', { path }),
  viewable: (path: string) => invoke<string>('viewable', { path }),
  rotateFile: (path: string, turns: number) => invoke<Saved>('rotate_file', { path, turns }),
  /** The number Windows gives this file, or nothing. Sent after the stamp when it's saved over. */
  fileId: (path: string) => invoke<string>('file_id', { path }),
  /** What saving over this file would lose, and whether it keeps its pixels exactly (then send a PNG). */
  wouldLose: (f: Entry) => invoke<{ lost: string[]; lossless: boolean }>('would_lose', { path: f.path, stamp: f.stamp }),
  /** `agreed`: losing part of the file was asked about. `source`: the file the edit started from, whose photo information a saved JPEG keeps (`keep`). */
  saveImage: (path: string, bytes: Uint8Array, source?: Entry, keep: Keep = 'all', agreed = false) => invoke<Saved>('save_image', bytes, {
    headers: { path: encodeURIComponent(path), ...(source ? { source: encodeURIComponent(source.path), stamp: source.stamp } : {}), ...(agreed ? { agreed: 'yes' } : {}), meta: keep },
  }),
  copyPng: (bytes: Uint8Array) => invoke<void>('copy_png', bytes),
  pasteClipboard: () => invoke<string | null>('paste_clipboard'),
  appPaths: () => invoke<{ pasted: string; pictures: string | null }>('app_paths'),
  openStore: (codec: 'heif' | 'hevc' | 'raw') => invoke<void>('open_store', { codec }),
  ratings: (folder: string) => invoke<Marks>('ratings', { folder }),
  /** Sets the pick, the stars or both, and leaves the other as it is. Returns what it has now. */
  changeRating: (path: string, change: Partial<Rating>) => invoke<Rating>('change_rating', { path, ...change }),
  /** Forgets a file's pick and stars, and returns them. */
  takeRating: (path: string) => invoke<Rating>('take_rating', { path }),
  /** A file was moved: its stars go along, and it gets this flag. Returns what it had. */
  moveRating: (from: string, to: string, flag: number) => invoke<Rating>('move_rating', { from, to, flag }),
  /** Starts dragging the file out to another app; resolves when it's dropped (true) or cancelled. */
  dragOut: (path: string) => invoke<boolean>('drag_out', { path }),
  /** Fails with 'no-bin', deleting nothing, when the drive has no Recycle Bin. */
  deleteToTrash: (path: string) => invoke<void>('delete_to_trash', { path }),
  restoreFromTrash: (path: string) => invoke<void>('restore_from_trash', { path }),
  /** Moves an image into a folder (made if needed); returns its new path. */
  moveToFolder: (path: string, folder: string) => invoke<string>('move_to_folder', { path, folder }),
  deletePermanently: (path: string) => invoke<void>('delete_permanently', { path }),
  copyImage: (path: string) => invoke<void>('copy_image', { path }),
  copyText: (text: string) => invoke<void>('copy_text', { text }),
  showInFolder: (path: string) => invoke<void>('show_in_folder', { path }),
  openWith: (path: string) => invoke<void>('open_with', { path }),
  setWallpaper: (path: string) => invoke<void>('set_wallpaper', { path }),
  /** The same from a picture the page drew (PNG bytes). */
  setWallpaperPng: (bytes: Uint8Array) => invoke<void>('set_wallpaper_png', bytes),
  checkUpdate: () => invoke<UpdateInfo>('check_update'),
  downloadUpdate: (url: string, name: string) => invoke<string>('download_update', { url, name }),
  installUpdate: (path: string) => invoke<void>('install_update', { path }),
  openRepoPage: (url: string) => invoke<void>('open_repo_page', { url }),
  defaultStatus: () => invoke<DefaultStatus>('default_status'),
  openDefaultApps: () => invoke<void>('open_default_apps'),
  /** Shows the window as it should open (remembered, maximized or fullscreen). True if fullscreen. */
  showMain: () => invoke<boolean>('show_main'),
  /** Colours Windows' title bar (#rrggbb). */
  setTitleBar: (color: string) => invoke<void>('set_title_bar', { color }),
  /** The language chosen in Settings ('' for the one of Windows), and the one it comes to. */
  language: () => invoke<Language>('language'),
  setLanguage: (choice: string) => invoke<Language>('set_language', { choice }),
  windowMode: () => invoke<WindowMode>('window_mode'),
  setWindowMode: (mode: WindowMode) => invoke<void>('set_window_mode', { mode }),
  problemLog: () => invoke<ProblemLog>('problem_log'),
  /** False if the file couldn't be emptied. */
  clearProblems: () => invoke<boolean>('clear_problems'),
  recordProblems: (on: boolean) => invoke<boolean>('record_problems', { on }),
  /** 'last' if Gazou ended without closing, 'other' if another window did meanwhile. Says it once. */
  endedBadly: () => invoke<'last' | 'other' | null>('ended_badly'),
  pageProblem: (line: number, column: number) => invoke<void>('page_problem', { line, column }),
  /** The picture on screen couldn't be shown, for the problem log: not which, not why. */
  notShown: () => { invoke('not_shown').catch(() => {}); },
};

export type ProblemLog = {
  on: boolean;
  /** 'another': another open Gazou keeps the list. 'nobody': this one keeps none. */
  keeper: 'here' | 'another' | 'nobody';
  list: Array<{ when: string; version: string; place: string; what: string; fix: string; code: number; detail: string; spot: string; times: number }>;
  report: string;
};

export type Language = { choice: string; lang: string };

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

export const errText = (e: unknown) => (typeof e === 'string' ? e : e instanceof Error ? e.message : t('Something went wrong.'));

export function formatBytes(n: number) {
  if (n < 1024) return t('{n} B||bytes', { n });
  if (n < 1024 * 1024) return t('{n} KB||kilobytes', { n: num(Math.round(n / 1024)) });
  return t('{n} MB||megabytes', { n: num(n / 1024 / 1024, 1) });
}
export function formatDate(ms: number) {
  if (!ms) return '';
  const d = new Date(ms);
  if (language() !== 'en') return d.toLocaleString(language(), { dateStyle: 'medium', timeStyle: 'short' });
  const p = (x: number) => String(x).padStart(2, '0');
  return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())} ${p(d.getHours())}:${p(d.getMinutes())}`;
}
