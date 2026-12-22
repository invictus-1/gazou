import type { Keep, SortBy } from './api';

/** User preferences, kept in localStorage. Theme and filmstrip live in App's own state. */
export type Prefs = {
  /** Fit also enlarges images smaller than the window (off: small images stay at 100%). */
  enlargeSmall: boolean;
  /** What the mouse wheel does; Ctrl+wheel always zooms. */
  wheel: 'zoom' | 'navigate';
  slideshowSeconds: number;
  /** Rotations are written to the file right away (losslessly for JPEG). Off: rotate, then Save. */
  autoSaveRotation: boolean;
  confirmDelete: boolean;
  /** Folder order; "windows" follows the File Explorer window showing the folder. public/early.js reads these two. */
  sortBy: SortBy;
  sortDesc: boolean;
  /** Pick, reject and stars (P, X, Ctrl+1–5), their filmstrip badges and filters. Off until wanted. */
  culling: boolean;
  /** After Pick or Reject, move on to the next image. */
  advanceOnFlag: boolean;
  /** What Pick and Reject do besides marking: move the image to a folder, or (Reject) to the Recycle Bin. */
  pickAction: 'mark' | 'move';
  rejectAction: 'mark' | 'move' | 'recycle';
  /** Where they move it; empty: a "Picks" or "Rejects" folder next to the image. */
  pickFolder: string;
  rejectFolder: string;
  /** Last used export settings. */
  exportFormat: 'jpg' | 'png' | 'webp';
  exportQuality: number;
  exportKeep: Keep;
  /** Markup: colour and size step (0 small, 1 medium, 2 large). */
  markColor: string;
  markSize: 0 | 1 | 2;
};

export const DEFAULT_PREFS: Prefs = {
  enlargeSmall: true, wheel: 'zoom', slideshowSeconds: 4, autoSaveRotation: true, confirmDelete: false,
  sortBy: 'windows', sortDesc: false,
  culling: false, advanceOnFlag: true, pickAction: 'mark', rejectAction: 'mark', pickFolder: '', rejectFolder: '',
  exportFormat: 'jpg', exportQuality: 85, exportKeep: 'nolocation',
  markColor: '#ff3b30', markSize: 1,
};

const KEY = 'gazou.prefs';
export function loadPrefs(): Prefs {
  try { return { ...DEFAULT_PREFS, ...JSON.parse(localStorage.getItem(KEY) || '{}') }; } catch { return DEFAULT_PREFS; }
}
/** Writes only what changed: another window may have changed something else meanwhile. */
export function savePrefs(old: Prefs, now: Prefs) {
  const changed = Object.entries(now).filter(([k, v]) => v !== old[k as keyof Prefs]);
  localStorage.setItem(KEY, JSON.stringify({ ...loadPrefs(), ...Object.fromEntries(changed) }));
}
