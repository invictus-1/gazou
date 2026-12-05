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
};

export const DEFAULT_PREFS: Prefs = { enlargeSmall: true, wheel: 'zoom', slideshowSeconds: 4, autoSaveRotation: true, confirmDelete: false };

const KEY = 'gazou.prefs';
export function loadPrefs(): Prefs {
  try { return { ...DEFAULT_PREFS, ...JSON.parse(localStorage.getItem(KEY) || '{}') }; } catch { return DEFAULT_PREFS; }
}
export const savePrefs = (p: Prefs) => localStorage.setItem(KEY, JSON.stringify(p));
