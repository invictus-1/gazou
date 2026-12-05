import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { convertFileSrc } from '@tauri-apps/api/core';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { getCurrentWebview } from '@tauri-apps/api/webview';
import { open as openDialog, save as saveDialog } from '@tauri-apps/plugin-dialog';
import {
  api, baseName, serveFolder, canEdit, canRotateOnDisk, canView, dirName, Entry, errText, ext, fileUrl, Folder, formatBytes, formatDate, Info,
} from './api';
import { Adjust, Edits, encode, hasGeometry, isDirty, NO_EDITS, Rect, renderGeometry, saveableExt } from './edit';
import { Stage, Shown, MIN_ZOOM, MAX_ZOOM } from './Stage';
import { Filmstrip, releaseThumbs } from './Filmstrip';
import { CropOverlay, centredRect } from './Crop';
import { UpdatesDialog, useAutoUpdateCheck } from './Updates';
import { isLightTheme, isTheme, SettingsDialog, Theme } from './Settings';
import { loadPrefs, Prefs, savePrefs } from './prefs';
import {
  Button, ContextMenu, Dialog, EmptyState, FileTitle, Icon, IconButton, Kbd, MenuItem, MetaList, Panel, PanelSection,
  SegmentedControl, Slider, Toast, Toolbar, ToolbarDivider, ZoomControl,
} from './ui';

type ToastState = { id: number; text: string; tone: 'success' | 'neutral' | 'danger'; icon?: Parameters<typeof Icon>[0]['name']; undo?: () => void; action?: { label: string; run: () => void } };
type DialogState =
  | { kind: 'unsaved'; name: string; then: () => void }
  | { kind: 'delete'; path: string }
  | { kind: 'shortcuts' }
  | { kind: 'updates' }
  | { kind: 'settings' }
  | { kind: 'trash'; path: string };
type Ratio = 'free' | 'original' | '1:1' | '4:3' | '16:9';

const OPEN_EXTENSIONS = ['jpg', 'jpeg', 'jfif', 'png', 'gif', 'webp', 'avif', 'bmp', 'ico', 'svg', 'tif', 'tiff', 'heic'];
const ZOOM_STEP = 1.25;

const SHORTCUTS: Array<[string, string]> = [
  ['Previous / next image', '← / →'], ['First / last image', 'Home / End'], ['Zoom in / out', '+ / −, wheel'],
  ['Fit to window / actual size', '0 / 1'], ['Rotate right / left', 'R / Shift+R'], ['Flip horizontal / vertical', 'H / V'],
  ['Edit panel / Info panel', 'E / I'], ['Crop', 'C'], ['Save / Save as', 'Ctrl+S / Ctrl+Shift+S'], ['Undo / Redo', 'Ctrl+Z / Ctrl+Y'],
  ['Copy image / copy file path', 'Ctrl+C / Ctrl+Shift+C'], ['Delete (to Recycle Bin)', 'Delete'], ['Delete permanently', 'Shift+Delete'],
  ['Fullscreen', 'F / F11'], ['Slideshow (Space pauses)', 'F5'], ['Show or hide filmstrip', 'T'], ['Open', 'Ctrl+O'],
  ['Settings', 'Ctrl+,'], ['Keyboard shortcuts', '?'], ['Close panel, exit fullscreen', 'Esc'],
];

const ls = {
  get: <T,>(k: string, d: T): T => { try { const v = localStorage.getItem('gazou.' + k); return v == null ? d : JSON.parse(v); } catch { return d; } },
  set: (k: string, v: unknown) => localStorage.setItem('gazou.' + k, JSON.stringify(v)),
};

const rotateRectCW = (r: Rect): Rect => ({ x: 1 - (r.y + r.h), y: r.x, w: r.h, h: r.w });
const rotateRect = (r: Rect | null, turns: number) => {
  if (!r) return r;
  let out = r;
  for (let i = 0; i < ((turns % 4) + 4) % 4; i++) out = rotateRectCW(out);
  return out;
};

export default function App() {
  const [files, setFiles] = useState<Entry[]>([]);
  const [index, setIndex] = useState(0);
  const [folder, setFolder] = useState('');
  const [loading, setLoading] = useState(true);
  const current: Entry | undefined = files[index];
  const curKey = current ? `${current.path}|${current.modified}` : '';
  const filesRef = useRef(files);
  filesRef.current = files;

  const [zoom, setZoom] = useState<number | null>(null);
  const [scale, setScale] = useState(1);
  // The current image's URL, with the file (path and version) it belongs to: for a moment after
  // moving to another image it is still the previous one's.
  const [base, setBase] = useState<{ key: string; url: string } | null>(null);
  const [viewError, setViewError] = useState<string | null>(null);
  const original = useRef<Shown | null>(null);
  const [originalReady, setOriginalReady] = useState(0);

  // Rotation that is shown immediately and written to disk a moment later (several presses → one write).
  const [visualTurns, setVisualTurns] = useState<{ path: string; turns: number; awaiting?: number } | null>(null);
  const rotateTimer = useRef<number>();

  const [edits, setEdits] = useState<Edits>(NO_EDITS);
  const history = useRef<{ undo: Edits[]; redo: Edits[]; lastKey: string; lastAt: number }>({ undo: [], redo: [], lastKey: '', lastAt: 0 });
  const [working, setWorking] = useState<string | null>(null);
  const [cropMode, setCropMode] = useState(false);
  const [cropRect, setCropRect] = useState<Rect>({ x: 0, y: 0, w: 1, h: 1 });
  const [cropRatio, setCropRatio] = useState<Ratio>('free');
  const [saving, setSaving] = useState(false);

  const [panel, setPanel] = useState<'edit' | 'info' | null>(null);
  const [info, setInfo] = useState<Info | null>(null);
  const [film, setFilm] = useState<boolean>(() => ls.get('filmstrip', true));
  const [theme, setTheme] = useState<Theme>(() => { const t = ls.get<unknown>('theme', 'dark'); return isTheme(t) ? t : 'dark'; });
  const [systemLight, setSystemLight] = useState(() => matchMedia('(prefers-color-scheme: light)').matches);
  const shownTheme = theme === 'system' ? (systemLight ? 'light' : 'dark') : theme;
  const [prefs, setPrefsState] = useState<Prefs>(loadPrefs);
  const setPrefs = (p: Prefs) => { setPrefsState(p); savePrefs(p); };
  const [fullscreen, setFullscreen] = useState(false);
  const [idle, setIdle] = useState(false);
  const [slideshow, setSlideshow] = useState<{ paused: boolean } | null>(null);
  const [toast, setToast] = useState<ToastState | null>(null);
  const [menu, setMenu] = useState<{ x: number; y: number; items: MenuItem[] } | null>(null);
  const [dialog, setDialog] = useState<DialogState | null>(null);
  const [dragOver, setDragOver] = useState(false);
  const [recent, setRecent] = useState<string[]>(() => ls.get('recent', []));

  const dirty = isDirty(edits);
  const path = current?.path ?? '';

  /* ---------- toasts ---------- */
  const toastTimer = useRef<number>();
  // The last undoable file action (rotation, delete) stays undoable with Ctrl+Z after its toast is gone.
  const lastUndo = useRef<(() => void) | null>(null);
  const say = useCallback((text: string, tone: ToastState['tone'] = 'neutral', icon?: ToastState['icon'], undo?: () => void) => {
    let wrapped: (() => void) | undefined;
    if (undo) {
      wrapped = () => { if (lastUndo.current === wrapped) lastUndo.current = null; undo(); };
      lastUndo.current = wrapped;
    }
    setToast({ id: Date.now(), text, tone, icon, undo: wrapped });
  }, []);
  const armToast = (ms: number) => { clearTimeout(toastTimer.current); toastTimer.current = window.setTimeout(() => setToast(null), ms); };
  useEffect(() => { if (toast) armToast(toast.action ? 9000 : toast.tone === 'danger' ? 6000 : 4000); }, [toast]);

  /* ---------- updates: a quiet daily check ---------- */
  useAutoUpdateCheck((latest) => setToast({
    id: Date.now(), text: `Gazou ${latest} is available`, tone: 'neutral', icon: 'download',
    action: { label: 'View', run: () => setDialog({ kind: 'updates' }) },
  }));

  /* ---------- opening ---------- */
  // Writes a rotation that is still waiting for its short delay (set further down).
  const flushRotation = useRef<() => Promise<void> | void>(() => {});
  // guard (further down) asks before unsaved edits are dropped; for handlers made once at mount.
  const guardRef = useRef<(then: () => void) => void>((then) => then());
  const openFolder = useCallback(async (listing: Promise<Folder | null>) => {
    try {
      const f = await listing;
      if (!f) return;
      if (!f.files.length) { say('No images in that folder.', 'danger'); return; }
      flushRotation.current();
      serveFolder(f);
      setFiles(f.files); setIndex(f.index); setFolder(f.folder);
      setZoom(null); setEdits(NO_EDITS); setCropMode(false); setMenu(null);
      history.current = { undo: [], redo: [], lastKey: '', lastAt: 0 };
      const r = [f.folder, ...ls.get<string[]>('recent', []).filter((x) => x.toLowerCase() !== f.folder.toLowerCase())].slice(0, 5);
      ls.set('recent', r); setRecent(r);
    } catch (e) {
      say(errText(e), 'danger');
    }
  }, [say]);
  const openPath = useCallback((p: string) => openFolder(api.listFolder(p)), [openFolder]);

  const pickFile = useCallback(async () => {
    const p = await openDialog({ multiple: false, directory: false, filters: [{ name: 'Images', extensions: OPEN_EXTENSIONS }] });
    if (typeof p === 'string') openPath(p);
  }, [openPath]);

  useEffect(() => {
    const win = getCurrentWindow();
    performance.mark('gz-mounted');
    // public/early.js has usually listed the launch folder (and started loading its image) already.
    const early = (window as { __gazouEarly?: { folder: Promise<Folder | null> } }).__gazouEarly;
    openFolder(early ? early.folder : api.launchPath().then((p) => (p ? api.listFolder(p) : null))).finally(() => { setLoading(false); performance.mark('gz-listed'); api.showMain().then(setFullscreen).catch(() => { win.show(); win.setFocus(); }); });
    const un = getCurrentWebview().onDragDropEvent((e) => {
      const t = e.payload.type;
      if (t === 'enter' || t === 'over') setDragOver(true);
      else if (t === 'drop') { setDragOver(false); const p = e.payload.paths[0]; if (p) guardRef.current(() => openPath(p)); }
      else setDragOver(false);
    });
    return () => { un.then((f) => f()); };
  }, [openPath]);

  useEffect(() => { document.documentElement.dataset.theme = shownTheme; ls.set('theme', theme); }, [theme, shownTheme]);
  useEffect(() => {
    const mq = matchMedia('(prefers-color-scheme: light)');
    const on = () => setSystemLight(mq.matches);
    mq.addEventListener('change', on);
    return () => mq.removeEventListener('change', on);
  }, []);
  useEffect(() => { ls.set('filmstrip', film); }, [film]);
  useEffect(() => {
    getCurrentWindow().setTitle(current ? `${current.name}${dirty ? ' •' : ''} — Gazou` : 'Gazou');
  }, [current?.name, dirty]); // eslint-disable-line react-hooks/exhaustive-deps

  /* ---------- the current image's URL (TIFF via a cached PNG; HEIC/RAW not yet) ---------- */
  useEffect(() => {
    let live = true;
    original.current = null;
    setWorking(null);
    if (!current) { setBase(null); setViewError(null); return; }
    if (!canView(current.path)) { setBase(null); setViewError(`${ext(current.path).toUpperCase()} files can't be shown yet.`); return; }
    setViewError(null);
    const key = curKey;
    if (['tif', 'tiff'].includes(ext(current.path))) {
      api.viewable(current.path).then((p) => live && setBase({ key, url: `${convertFileSrc(p)}?v=${current.modified}` }), (e) => live && setViewError(errText(e)));
    } else setBase({ key, url: fileUrl(current.path, current.modified) });
    return () => { live = false; };
  }, [current?.path, current?.modified]); // eslint-disable-line react-hooks/exhaustive-deps

  // Decode the neighbours ahead of time so ← and → are instant, but only once the current image
  // is on screen (or has failed), so they never compete with it.
  const baseSrc = base?.url ?? null;
  const baseFresh = !!base && base.key === curKey;
  const [settledSrc, setSettledSrc] = useState<string | null>(null);
  const settled = !current || !!viewError || (baseFresh && settledSrc === baseSrc);
  useEffect(() => { if (settled && baseSrc) releaseThumbs(); }, [settled, baseSrc]);
  const prefetched = useRef<HTMLImageElement[]>([]);
  useEffect(() => {
    if (!settled) return;
    let stop = false;
    const ims: HTMLImageElement[] = [];
    prefetched.current = ims;
    // One at a time, so they don't slow each other down: next, previous, the one after. Then
    // touch "next" again: big photos can overflow the decoded-image cache, and the least recently
    // used one goes first, so this keeps the likeliest next image.
    (async () => {
      for (const d of [1, -1, 2]) {
        const f = files[index + d];
        if (stop) return;
        if (!f || !canView(f.path) || ['tif', 'tiff'].includes(ext(f.path))) continue;
        const im = new Image();
        im.decoding = 'async';
        im.crossOrigin = 'anonymous';
        im.src = fileUrl(f.path, f.modified);
        ims.push(im);
        await im.decode().catch(() => {});
      }
      if (!stop && ims.length > 1) await ims[0].decode().catch(() => {});
    })();
    // Stop fetching the ones not loaded yet (a finished one is left alone: it may be the next image).
    return () => { stop = true; for (const im of ims) if (!im.complete) im.src = ''; };
  }, [files, index, settled]);

  /* ---------- working image for pending rotate/flip/crop ---------- */
  const geomKey = `${edits.turns}|${edits.flipH}|${edits.flipV}|${cropMode ? '' : JSON.stringify(edits.crop)}`;
  useEffect(() => {
    const o = original.current;
    if (!o || !hasGeometry(edits, !cropMode)) { setWorking(null); return; }
    let live = true, url = '';
    const canvas = renderGeometry(o.el, o.w, o.h, edits, !cropMode);
    const transparent = ['png', 'webp', 'gif', 'svg', 'ico', 'avif'].includes(ext(path));
    canvas.toBlob((b) => {
      if (!b || !live) return;
      url = URL.createObjectURL(b);
      setWorking(url);
    }, transparent ? 'image/png' : 'image/jpeg', 0.92);
    return () => { live = false; if (url) URL.revokeObjectURL(url); };
  }, [geomKey, originalReady]); // eslint-disable-line react-hooks/exhaustive-deps

  const stageSrc = working ?? baseSrc;
  /** False for files that can't be displayed (HEIC, damaged): image actions are off. */
  const showing = baseFresh && !viewError;
  const showingRef = useRef(showing);
  showingRef.current = showing;

  const onShown = useCallback((s: Shown | null) => {
    setSettledSrc(baseSrc);
    const early = (window as { __gazouEarly?: { image: unknown } }).__gazouEarly;
    if (early) early.image = null; // the launch image is on screen: its preload can go
    if (s && s.src === baseSrc) {
      original.current = s;
      setOriginalReady((n) => n + 1);
    }
    setVisualTurns((v) => (v && v.awaiting != null && s && s.src === baseSrc && current && current.modified === v.awaiting ? null : v));
  }, [baseSrc, current]);

  /* ---------- edits with undo/redo ---------- */
  const applyEdit = useCallback((next: Edits | ((e: Edits) => Edits), key = 'step') => {
    setEdits((prev) => {
      const n = typeof next === 'function' ? next(prev) : next;
      const h = history.current;
      const now = Date.now();
      if (key !== h.lastKey || now - h.lastAt > 700) h.undo.push(prev);
      h.lastKey = key; h.lastAt = now; h.redo = [];
      return n;
    });
  }, []);
  const resetEdits = useCallback(() => {
    setEdits(NO_EDITS); setCropMode(false);
    history.current = { undo: [], redo: [], lastKey: '', lastAt: 0 };
  }, []);

  /* ---------- navigation (asks first when there are unsaved edits) ---------- */
  const guard = useCallback((then: () => void) => {
    if (dirty && current) setDialog({ kind: 'unsaved', name: current.name, then });
    else then();
  }, [dirty, current]);
  guardRef.current = guard;

  const goTo = useCallback((i: number) => {
    if (!files.length) return;
    const n = Math.max(0, Math.min(files.length - 1, i));
    if (n === index) return;
    guard(() => {
      flushRotation.current();
      setIndex(n); setZoom(null); resetEdits(); setMenu(null);
    });
  }, [files.length, index, guard, resetEdits]);

  /* ---------- rotation ---------- */
  // Image URLs carry the file's modified time, so a changed file must get a new one even where the
  // file system keeps times coarsely (FAT32: 2 s) and the save landed in the same tick.
  const newVersion = <T extends { modified: number }>(p: string, saved: T): T => {
    const was = filesRef.current.find((f) => f.path === p)?.modified ?? 0;
    return saved.modified > was ? saved : { ...saved, modified: was + 1 };
  };
  const commitRotation = useCallback(async (p: string, turns: number) => {
    const t = ((turns % 4) + 4) % 4;
    if (!t) { setVisualTurns((v) => (v?.path === p ? null : v)); return; }
    try {
      const saved = newVersion(p, await api.rotateFile(p, t));
      setFiles((fs) => fs.map((f) => (f.path === p ? { ...f, modified: saved.modified, size: saved.size } : f)));
      setVisualTurns((v) => (v?.path === p ? { ...v, awaiting: saved.modified } : v));
      say(saved.lossless ? 'Rotated and saved' : 'Rotated and saved (re-encoded at high quality)', 'success', 'check', async () => {
        try {
          const back = newVersion(p, await api.rotateFile(p, 4 - t));
          setFiles((fs) => fs.map((f) => (f.path === p ? { ...f, modified: back.modified, size: back.size } : f)));
        } catch (e) { say(errText(e), 'danger'); }
      });
    } catch (e) {
      setVisualTurns((v) => (v?.path === p ? null : v));
      say(errText(e), 'danger');
    }
  }, [say]);

  flushRotation.current = () => {
    if (rotateTimer.current && visualTurns && visualTurns.awaiting == null) {
      clearTimeout(rotateTimer.current); rotateTimer.current = undefined;
      return commitRotation(visualTurns.path, visualTurns.turns);
    }
  };

  const rotate = useCallback((d: 1 | -1) => {
    if (!current || !showingRef.current) return;
    if (dirty || cropMode || !canRotateOnDisk(current.path) || !prefs.autoSaveRotation) {
      if (canEdit(current.path)) {
        applyEdit((e) => ({ ...e, turns: e.turns + d, crop: rotateRect(e.crop, d === 1 ? 1 : 3) }));
        if (cropMode) setCropRect((r) => rotateRect(r, d === 1 ? 1 : 3)!);
        return;
      }
      say(`Rotation isn't saved for ${ext(current.path).toUpperCase()} files.`, 'neutral', 'info');
    }
    const p = current.path;
    setVisualTurns((v) => {
      const base = v && v.path === p && v.awaiting == null ? v.turns : 0;
      return { path: p, turns: base + d };
    });
    if (!canRotateOnDisk(p)) return;
    clearTimeout(rotateTimer.current);
    rotateTimer.current = window.setTimeout(() => {
      rotateTimer.current = undefined;
      setVisualTurns((v) => { if (v && v.path === p && v.awaiting == null) commitRotation(p, v.turns); return v; });
    }, 450);
  }, [current, dirty, cropMode, applyEdit, commitRotation, say, prefs.autoSaveRotation]);

  const flip = useCallback((axis: 'h' | 'v') => {
    if (!current || !showingRef.current) return;
    if (!canEdit(current.path)) { say("Flipping isn't available for this file type.", 'neutral', 'info'); return; }
    applyEdit((e) => {
      const c = e.crop;
      if (axis === 'h') return { ...e, flipH: !e.flipH, crop: c && { ...c, x: 1 - c.x - c.w } };
      return { ...e, flipV: !e.flipV, crop: c && { ...c, y: 1 - c.y - c.h } };
    });
    if (cropMode) setCropRect((c) => (axis === 'h' ? { ...c, x: 1 - c.x - c.w } : { ...c, y: 1 - c.y - c.h }));
    setPanel('edit');
  }, [current, cropMode, applyEdit, say]);

  /* ---------- crop ---------- */
  const shownAspect = useRef(1);
  const geomAspect = () => {
    const o = original.current;
    if (!o) return 1;
    return edits.turns % 2 ? o.h / o.w : o.w / o.h;
  };
  const ratioValue = (r: Ratio): number | null => {
    const a = geomAspect();
    const land = a >= 1;
    switch (r) {
      case 'original': return a;
      case '1:1': return 1;
      case '4:3': return land ? 4 / 3 : 3 / 4;
      case '16:9': return land ? 16 / 9 : 9 / 16;
      default: return null;
    }
  };
  const startCrop = () => {
    if (!current || !showingRef.current) return;
    if (!canEdit(current.path)) { say("Cropping isn't available for this file type.", 'neutral', 'info'); return; }
    setPanel('edit');
    setCropRect(edits.crop ?? { x: 0, y: 0, w: 1, h: 1 });
    setCropMode(true); setZoom(null);
  };
  const applyCrop = () => {
    const full = cropRect.x <= 0.0005 && cropRect.y <= 0.0005 && cropRect.w >= 0.999 && cropRect.h >= 0.999;
    applyEdit((e) => ({ ...e, crop: full ? null : cropRect }), 'crop');
    setCropMode(false); setZoom(null);
  };
  const setRatio = (r: Ratio) => { setCropRatio(r); setCropRect(centredRect(ratioValue(r), geomAspect())); };

  /* ---------- saving ---------- */
  const doSave = useCallback(async (target?: string): Promise<boolean> => {
    const o = original.current;
    if (!current || !o) return false;
    const to = target ?? current.path;
    const toExt = ext(to);
    if (!saveableExt(toExt)) { say(`Can't save as .${toExt}. Choose JPEG, PNG, WebP, BMP or TIFF.`, 'danger'); return false; }
    setSaving(true);
    try {
      const bytes = await encode(o.el, cropMode ? { ...edits, crop: cropRect } : edits, toExt);
      const saved = newVersion(to, await api.saveImage(to, bytes));
      if (!target || to.toLowerCase() === current.path.toLowerCase()) {
        setFiles((fs) => fs.map((f) => (f.path === current.path ? { ...f, modified: saved.modified, size: saved.size } : f)));
        resetEdits();
        say(`Saved ${current.name}`, 'success', 'check');
      } else {
        resetEdits();
        if (dirName(to).toLowerCase() === folder.toLowerCase()) await openPath(to);
        say(`Saved ${baseName(to)}`, 'success', 'check');
      }
      return true;
    } catch (e) {
      say(errText(e), 'danger');
      return false;
    } finally { setSaving(false); }
  }, [current, edits, cropMode, cropRect, folder, openPath, resetEdits, say]);

  const saveAs = useCallback(async () => {
    if (!current) return false;
    const e = ext(current.path);
    const stem = current.path.replace(/\.[^.\\/]+$/, '');
    const def = saveableExt(e) ? `${stem}-edited.${e}` : `${stem}-edited.png`;
    const to = await saveDialog({ defaultPath: def, filters: [
      { name: 'JPEG', extensions: ['jpg', 'jpeg'] }, { name: 'PNG', extensions: ['png'] }, { name: 'WebP', extensions: ['webp'] },
      { name: 'BMP', extensions: ['bmp'] }, { name: 'TIFF', extensions: ['tif', 'tiff'] }] });
    if (!to) return false;
    return doSave(to);
  }, [current, doSave]);

  const save = useCallback(() => {
    if (!current || (!dirty && !cropMode)) return;
    if (!saveableExt(ext(current.path))) saveAs(); else doSave();
  }, [current, dirty, cropMode, doSave, saveAs]);

  /* ---------- delete ---------- */
  const removeFromList = useCallback((p: string) => {
    setFiles((fs) => {
      const i = fs.findIndex((f) => f.path === p);
      const next = fs.filter((f) => f.path !== p);
      setIndex((cur) => Math.max(0, Math.min(next.length - 1, i < cur ? cur - 1 : cur)));
      return next;
    });
    resetEdits(); setZoom(null);
  }, [resetEdits]);

  const del = useCallback(async (p: string) => {
    try {
      await api.deleteToTrash(p);
      removeFromList(p);
      say('Moved to Recycle Bin', 'neutral', 'trash', async () => {
        try { await api.restoreFromTrash(p); guardRef.current(() => openPath(p)); } catch (e) { say(errText(e), 'danger'); }
      });
    } catch (e) { say(`Can't delete ${baseName(p)}. ${errText(e)}`, 'danger'); }
  }, [removeFromList, openPath, say]);

  const askDelete = () => { if (!current) return; if (prefs.confirmDelete) setDialog({ kind: 'trash', path: current.path }); else del(current.path); };

  const delPermanently = useCallback(async (p: string) => {
    try { await api.deletePermanently(p); removeFromList(p); say(`Deleted ${baseName(p)}`, 'neutral', 'trash'); }
    catch (e) { say(errText(e), 'danger'); }
  }, [removeFromList, say]);

  /* ---------- copy, wallpaper, etc ---------- */
  const copyImage = useCallback(async () => {
    if (!current || !showingRef.current) return;
    try { await api.copyImage(current.path); say('Copied image', 'success', 'check'); } catch (e) { say(errText(e), 'danger'); }
  }, [current, say]);
  const copyPath = useCallback(async () => {
    if (!current) return;
    await api.copyText(current.path); say('Copied file path', 'success', 'check');
  }, [current, say]);
  const setWallpaper = useCallback(async () => {
    if (!current || !showingRef.current) return;
    try { await api.setWallpaper(current.path); say('Set as desktop background', 'success', 'check'); } catch (e) { say(errText(e), 'danger'); }
  }, [current, say]);

  /* ---------- fullscreen, idle chrome, slideshow ---------- */
  const toggleFullscreen = useCallback(async (force?: boolean) => {
    const w = getCurrentWindow();
    const next = force ?? !(await w.isFullscreen());
    await w.setFullscreen(next);
    setFullscreen(next);
  }, []);
  const idleTimer = useRef<number>();
  const wake = () => {
    setIdle(false);
    clearTimeout(idleTimer.current);
    idleTimer.current = window.setTimeout(() => setIdle(true), 1500);
  };
  // A slideshow wraps around. Its edit keys are off (startSlideshow drops edits), and a rotation
  // still waiting to be written is written before moving on.
  const slideStep = useRef<(d: 1 | -1) => void>(() => {});
  slideStep.current = (d) => {
    const n = files.length;
    if (n < 2) return;
    // Edited from the toolbar meanwhile: wait rather than drop the edits.
    if (dirty || cropMode) { setSlideshow((s) => s && { paused: true }); return; }
    flushRotation.current();
    setIndex((i) => (i + d + n) % n); setZoom(null); resetEdits(); setMenu(null);
  };
  const slideHeld = !slideshow || slideshow.paused || !!dialog || !!menu;
  useEffect(() => {
    if (slideHeld || files.length < 2) return;
    const t = window.setInterval(() => slideStep.current(1), prefs.slideshowSeconds * 1000);
    return () => clearInterval(t);
  }, [slideHeld, files.length, prefs.slideshowSeconds]);
  const startSlideshow = () => { if (!files.length) return; guard(() => { resetEdits(); setSlideshow({ paused: false }); toggleFullscreen(true); }); };
  const stopSlideshow = () => { setSlideshow(null); toggleFullscreen(false); };

  /* ---------- info ---------- */
  useEffect(() => {
    if (panel !== 'info' || !current) return;
    let live = true;
    setInfo(null);
    api.fileInfo(current.path).then((i) => live && setInfo(i), () => {});
    return () => { live = false; };
  }, [panel, current?.path, current?.modified]); // eslint-disable-line react-hooks/exhaustive-deps

  /* ---------- zoom ---------- */
  const zoomBy = (k: number) => setZoom(Math.max(MIN_ZOOM, Math.min(MAX_ZOOM, scale * k)));
  const zoomMode: 'fit' | 'actual' | 'custom' = zoom == null ? 'fit' : Math.abs(zoom - 1) < 0.001 ? 'actual' : 'custom';

  /* ---------- menus ---------- */
  const moreItems = (): MenuItem[] => [
    { icon: 'folder-open', label: 'Open…', shortcut: 'Ctrl+O', run: () => guard(pickFile) },
    { icon: 'save', label: 'Save as…', shortcut: 'Ctrl+Shift+S', run: saveAs, disabled: !current || !original.current },
    '-',
    { icon: 'copy', label: 'Copy image', shortcut: 'Ctrl+C', run: copyImage, disabled: !showing },
    { icon: 'link', label: 'Copy file path', shortcut: 'Ctrl+Shift+C', run: copyPath, disabled: !current },
    { icon: 'folder', label: 'Show in folder', run: () => current && api.showInFolder(current.path), disabled: !current },
    { icon: 'open-with', label: 'Open with…', run: () => current && api.openWith(current.path), disabled: !current },
    { icon: 'wallpaper', label: 'Set as desktop background', run: setWallpaper, disabled: !showing },
    '-',
    { icon: 'play', label: 'Slideshow', shortcut: 'F5', run: startSlideshow, disabled: files.length < 2 },
    { icon: 'film', label: film ? 'Hide filmstrip' : 'Show filmstrip', shortcut: 'T', run: () => setFilm((f) => !f) },
    { icon: 'brightness', label: isLightTheme(shownTheme) ? 'Dark theme' : 'Light theme', run: () => setTheme(isLightTheme(shownTheme) ? 'dark' : 'light') },
    { icon: 'settings', label: 'Settings', shortcut: 'Ctrl+,', run: () => setDialog({ kind: 'settings' }) },
    { icon: 'keyboard', label: 'Keyboard shortcuts', shortcut: '?', run: () => setDialog({ kind: 'shortcuts' }) },
    { icon: 'download', label: 'Check for updates…', run: () => setDialog({ kind: 'updates' }) },
  ];
  const contextItems = (): MenuItem[] => [
    { icon: 'copy', label: 'Copy image', shortcut: 'Ctrl+C', run: copyImage, disabled: !showing },
    { icon: 'link', label: 'Copy file path', shortcut: 'Ctrl+Shift+C', run: copyPath },
    { icon: 'folder', label: 'Show in folder', run: () => current && api.showInFolder(current.path) },
    { icon: 'open-with', label: 'Open with…', run: () => current && api.openWith(current.path) },
    '-',
    { icon: 'rotate-right', label: 'Rotate right', shortcut: 'R', run: () => rotate(1), disabled: !showing },
    { icon: 'rotate-left', label: 'Rotate left', shortcut: 'Shift+R', run: () => rotate(-1), disabled: !showing },
    { icon: 'crop', label: 'Crop', shortcut: 'C', run: startCrop, disabled: !showing || !editable },
    { icon: 'wallpaper', label: 'Set as desktop background', run: setWallpaper, disabled: !showing },
    '-',
    { icon: 'info', label: 'Info', shortcut: 'I', run: () => setPanel('info') },
    { icon: 'trash', label: 'Delete', shortcut: 'Delete', danger: true, run: askDelete },
  ];

  /* ---------- keyboard: one handler, capture phase, so ← → always work ---------- */
  const keyRef = useRef<(e: KeyboardEvent) => void>(() => {});
  keyRef.current = (e: KeyboardEvent) => {
    const tag = (e.target as HTMLElement)?.tagName;
    if (tag === 'INPUT' && (e.target as HTMLInputElement).type === 'text') return;
    const ctrl = e.ctrlKey || e.metaKey, shift = e.shiftKey, k = e.key;
    let used = true;
    if (dialog) {
      if (k === 'Escape') setDialog(null); else used = false;
    } else if (menu) {
      if (k === 'Escape') setMenu(null); else used = false;
    } else if (cropMode && (k === 'Enter' || k === 'Escape')) {
      if (k === 'Enter') applyCrop(); else { setCropMode(false); setZoom(null); }
    } else if (ctrl && k.toLowerCase() === 'o') guard(pickFile);
    else if (ctrl && k === ',') setDialog({ kind: 'settings' });
    else if (!current) {
      if (ctrl && k.toLowerCase() === 'z' && lastUndo.current) { lastUndo.current(); setToast(null); }
      else if (!ctrl && (k.toLowerCase() === 'f' || k === 'F11')) toggleFullscreen();
      else if (k === 'Escape' && fullscreen) toggleFullscreen(false);
      else if (k === '?') setDialog({ kind: 'shortcuts' });
      else used = false;
    } else if (ctrl && shift && k.toLowerCase() === 's') saveAs();
    else if (ctrl && k.toLowerCase() === 's') save();
    else if (ctrl && shift && k.toLowerCase() === 'c') copyPath();
    else if (ctrl && k.toLowerCase() === 'c') copyImage();
    else if (ctrl && k.toLowerCase() === 'z') {
      const h = history.current;
      if (h.undo.length) { h.redo.push(edits); setEdits(h.undo.pop()!); h.lastKey = ''; }
      else if (lastUndo.current) { lastUndo.current(); setToast(null); }
    } else if (ctrl && k.toLowerCase() === 'y') {
      const h = history.current;
      if (h.redo.length) { h.undo.push(edits); setEdits(h.redo.pop()!); h.lastKey = ''; }
    } else if (ctrl) used = false;
    else if (k === 'ArrowRight' || k === 'PageDown') { if (slideshow) slideStep.current(1); else goTo(index + 1); }
    else if (k === 'ArrowLeft' || k === 'PageUp') { if (slideshow) slideStep.current(-1); else goTo(index - 1); }
    else if (slideshow && ['r', 'h', 'v', 'c', 'e'].includes(k.toLowerCase())) { /* no editing during a slideshow */ }
    else if (k === 'Home') goTo(0);
    else if (k === 'End') goTo(files.length - 1);
    else if (k === '+' || k === '=') zoomBy(ZOOM_STEP);
    else if (k === '-' || k === '_') zoomBy(1 / ZOOM_STEP);
    else if (k === '0') setZoom(null);
    else if (k === '1') setZoom(1);
    else if (k.toLowerCase() === 'r') rotate(shift ? -1 : 1);
    else if (k.toLowerCase() === 'h') flip('h');
    else if (k.toLowerCase() === 'v') flip('v');
    else if (k.toLowerCase() === 'e') { if (showing) setPanel((p) => (p === 'edit' ? null : 'edit')); }
    else if (k.toLowerCase() === 'i') setPanel((p) => (p === 'info' ? null : 'info'));
    else if (k.toLowerCase() === 'c') startCrop();
    else if (k.toLowerCase() === 't') setFilm((f) => !f);
    else if (k.toLowerCase() === 'f' || k === 'F11') toggleFullscreen();
    else if (k === 'F5') { if (slideshow) stopSlideshow(); else startSlideshow(); }
    else if (k === ' ' && slideshow) setSlideshow({ paused: !slideshow.paused });
    else if (k === 'Delete') { if (shift) setDialog({ kind: 'delete', path: current.path }); else askDelete(); }
    else if (k === '?') setDialog({ kind: 'shortcuts' });
    else if (k === 'Escape') {
      if (slideshow) stopSlideshow();
      else if (fullscreen) toggleFullscreen(false);
      else if (panel) setPanel(null);
      else used = false;
    } else used = false;
    if (used) { e.preventDefault(); e.stopPropagation(); }
  };
  useEffect(() => {
    const h = (e: KeyboardEvent) => keyRef.current(e);
    window.addEventListener('keydown', h, true);
    return () => window.removeEventListener('keydown', h, true);
  }, []);

  // Closing the window with unsaved edits asks first.
  const dirtyRef = useRef(false);
  dirtyRef.current = dirty;
  useEffect(() => {
    const w = getCurrentWindow();
    const un = w.onCloseRequested(async (e) => {
      if (rotateTimer.current) {
        e.preventDefault();
        try { await flushRotation.current(); } finally { w.destroy(); }
        return;
      }
      if (!dirtyRef.current) return;
      e.preventDefault();
      setDialog({ kind: 'unsaved', name: baseName(path), then: () => { dirtyRef.current = false; w.destroy(); } });
    });
    return () => { un.then((f) => f()); };
  }, [path]);

  /* ---------- render ---------- */
  const transparent = ['png', 'webp', 'gif', 'svg', 'ico', 'avif'].includes(ext(path));
  const chromeHidden = fullscreen && idle;
  const turnsShown = visualTurns && visualTurns.path === path ? visualTurns.turns : 0;
  const setAdj = (key: keyof Adjust) => (v: number) => applyEdit((e) => ({ ...e, adj: { ...e.adj, [key]: v } }), 'adj-' + key);
  const editable = !!current && canEdit(current.path);

  const toolbar = current && (
    <div className={'app-topbar' + (chromeHidden ? ' app-hidden' : '')}>
      <Toolbar>
        <FileTitle name={current.name} index={index + 1} total={files.length} />
        <ToolbarDivider />
        <IconButton icon="rotate-left" label="Rotate left" shortcut="Shift+R" onClick={() => rotate(-1)} disabled={!showing} />
        <IconButton icon="rotate-right" label="Rotate right" shortcut="R" onClick={() => rotate(1)} disabled={!showing} />
        <IconButton icon="crop" label="Crop" shortcut="C" active={cropMode} onClick={() => (cropMode ? applyCrop() : startCrop())} disabled={!editable || !showing} />
        <IconButton icon="adjust" label="Edit" shortcut="E" active={panel === 'edit'} onClick={() => setPanel((p) => (p === 'edit' ? null : 'edit'))} disabled={!showing} />
        <ToolbarDivider />
        <ZoomControl zoom={scale} mode={zoomMode} onZoomIn={() => zoomBy(ZOOM_STEP)} onZoomOut={() => zoomBy(1 / ZOOM_STEP)} onFit={() => setZoom(null)} onActual={() => setZoom(1)} />
        <ToolbarDivider />
        <IconButton icon="info" label="Info" shortcut="I" active={panel === 'info'} onClick={() => setPanel((p) => (p === 'info' ? null : 'info'))} />
        <IconButton icon="trash" label="Delete" shortcut="Delete" onClick={askDelete} />
        <IconButton icon="fullscreen" label={fullscreen ? 'Exit fullscreen' : 'Fullscreen'} shortcut="F11" onClick={() => toggleFullscreen()} />
        <IconButton icon="more" label="More" onClick={(e) => {
          const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
          setMenu({ x: Math.max(8, r.right - 260), y: r.bottom + 8, items: moreItems() });
        }} />
      </Toolbar>
    </div>
  );

  const editPanel = panel === 'edit' && current && (
    <Panel title="Edit" onClose={() => setPanel(null)} footer={editable ? (
      <>
        <Button variant="ghost" icon="undo" disabled={!dirty && !cropMode} onClick={resetEdits}>Revert</Button>
        <span className="gz-spacer" />
        <Button onClick={saveAs} disabled={saving}>Save as…</Button>
        <Button variant="primary" pending={dirty} disabled={(!dirty && !cropMode) || saving} onClick={save}>{saving ? 'Saving…' : 'Save'}</Button>
      </>
    ) : undefined}>
      {!editable ? (
        <p className="gz-caption">{ext(path).toUpperCase()} files can be viewed but not edited. Rotation still works on screen.</p>
      ) : (
        <>
          <PanelSection title="Rotate and flip">
            <div className="gz-section-row">
              <IconButton icon="rotate-left" label="Rotate left" shortcut="Shift+R" onClick={() => rotate(-1)} disabled={!showing} />
              <IconButton icon="rotate-right" label="Rotate right" shortcut="R" onClick={() => rotate(1)} disabled={!showing} />
              <IconButton icon="flip-horizontal" label="Flip horizontal" shortcut="H" active={edits.flipH} onClick={() => flip('h')} />
              <IconButton icon="flip-vertical" label="Flip vertical" shortcut="V" active={edits.flipV} onClick={() => flip('v')} />
            </div>
            <p className="gz-caption">{dirty ? 'Rotation joins your other edits until you save.' : 'Rotation is saved straight away.'}</p>
          </PanelSection>
          <PanelSection title="Crop" action={cropMode ? <Button variant="ghost" onClick={applyCrop}>Done <Kbd keys="Enter" /></Button>
            : <Button variant="ghost" icon="crop" onClick={startCrop}>{edits.crop ? 'Adjust crop' : 'Crop'}</Button>}>
            {cropMode && (
              <SegmentedControl<Ratio> label="Crop ratio" fullWidth value={cropRatio} onChange={setRatio} options={[
                { value: 'free', label: 'Free' }, { value: 'original', label: 'Orig.' }, { value: '1:1', label: '1:1' },
                { value: '4:3', label: '4:3' }, { value: '16:9', label: '16:9' }]} />
            )}
          </PanelSection>
          <PanelSection title="Adjust">
            <Slider label="Brightness" icon="brightness" value={edits.adj.b} onChange={setAdj('b')} />
            <Slider label="Contrast" icon="contrast" value={edits.adj.c} onChange={setAdj('c')} />
            <Slider label="Saturation" icon="saturation" value={edits.adj.s} onChange={setAdj('s')} />
            <Slider label="Warmth" icon="temperature" value={edits.adj.w} onChange={setAdj('w')} />
            <p className="gz-caption">Double-click a slider to reset it. ↑ ↓ adjust the focused slider.</p>
          </PanelSection>
        </>
      )}
    </Panel>
  );

  const shown = original.current;
  const infoPanel = panel === 'info' && current && (
    <Panel title="Info" onClose={() => setPanel(null)}>
      <PanelSection title="File">
        <MetaList rows={([
          ['Name', current.name],
          ['Dimensions', shown ? `${shown.w} × ${shown.h}` : '…'],
          ['Size', formatBytes(info?.size ?? current.size)],
          ['Type', ext(current.path).toUpperCase()],
          ['Modified', formatDate(info?.modified ?? current.modified)],
          ['Folder', folder],
        ] as Array<[string, string]>).filter(([, v]) => v)} />
      </PanelSection>
      {info && info.exif.length > 0 && (
        <PanelSection title="Camera"><MetaList rows={info.exif} /></PanelSection>
      )}
    </Panel>
  );

  const geomAspectNow = useMemo(() => geomAspect(), [edits.turns, originalReady]); // eslint-disable-line react-hooks/exhaustive-deps
  shownAspect.current = geomAspectNow;

  return (
    <div className="gz-window app" onMouseMove={fullscreen ? wake : undefined} onClick={() => menu && setMenu(null)}>
      <div className="gz-window-main">
        <div className="app-stage-col">
          {loading ? <div className="gz-stage" /> : !current ? (
            <div className="app-empty-wrap">
              <EmptyState onOpen={pickFile} over={dragOver} recent={recent} onOpenRecent={openPath} />
              <div className="app-empty-foot">
                <Button variant="ghost" icon="settings" onClick={() => setDialog({ kind: 'settings' })}>Settings</Button>
                <Button variant="ghost" icon="download" onClick={() => setDialog({ kind: 'updates' })}>Check for updates</Button>
              </div>
            </div>
          ) : (
            <Stage src={stageSrc} error={viewError} zoom={zoom} onZoom={setZoom} turns={turnsShown} adjust={edits.adj}
              transparent={transparent} insetTop={chromeHidden ? 0 : 60} onScale={setScale} onShown={onShown}
              enlarge={prefs.enlargeSmall} wheelNavigates={prefs.wheel === 'navigate'}
              onPrev={() => goTo(index - 1)} onNext={() => goTo(index + 1)} atStart={index === 0} atEnd={index === files.length - 1}
              panLocked={cropMode}
              onContextMenu={(e) => { e.preventDefault(); setMenu({ x: Math.min(e.clientX, window.innerWidth - 270), y: Math.min(e.clientY, window.innerHeight - 440), items: contextItems() }); }}
              overlay={cropMode ? (rect) => (
                <CropOverlay img={rect} rect={cropRect} ratio={ratioValue(cropRatio)} imgAspect={geomAspectNow} onChange={setCropRect}
                  pixels={original.current ? (edits.turns % 2 ? { w: original.current.h, h: original.current.w } : { w: original.current.w, h: original.current.h }) : { w: 0, h: 0 }} />
              ) : undefined}>
              {toolbar}
              {slideshow && <div className={'app-slideshow' + (chromeHidden ? ' app-hidden' : '')}><Icon name={slideshow.paused ? 'pause' : 'play'} />{slideshow.paused ? 'Paused · Space to resume' : 'Slideshow · Esc to stop'}</div>}
            </Stage>
          )}
          {current && film && !fullscreen && <Filmstrip files={files} index={index} onSelect={goTo} />}
        </div>
        {editPanel || infoPanel}
      </div>

      {toast && (
        <div className="app-toast" key={toast.id} onMouseEnter={() => clearTimeout(toastTimer.current)} onMouseLeave={() => armToast(2000)}>
          <Toast tone={toast.tone} icon={toast.icon} actionLabel={toast.undo ? 'Undo' : toast.action?.label}
            onAction={() => { if (toast.undo) toast.undo(); else toast.action?.run(); setToast(null); }} onClose={() => setToast(null)}>{toast.text}</Toast>
        </div>
      )}
      {menu && <div className="app-menu" style={{ left: menu.x, top: menu.y }} onClick={(e) => e.stopPropagation()}>
        <ContextMenu items={menu.items} onDone={() => setMenu(null)} />
      </div>}
      {dialog?.kind === 'unsaved' && (
        <Dialog title={`Save changes to ${dialog.name}?`} onCancel={() => setDialog(null)} actions={<>
          <Button variant="ghost" onClick={() => setDialog(null)}>Cancel</Button>
          <span className="gz-spacer" />
          <Button onClick={() => { const t = dialog.then; setDialog(null); resetEdits(); t(); }}>Discard</Button>
          <Button variant="primary" autoFocus onClick={async () => { const t = dialog.then; setDialog(null); if (await doSave()) t(); }}>Save</Button>
        </>}>Your edits will be lost if you don't save them.</Dialog>
      )}
      {dialog?.kind === 'delete' && (
        <Dialog title={`Delete ${baseName(dialog.path)} permanently?`} onCancel={() => setDialog(null)} actions={<>
          <span className="gz-spacer" />
          <Button variant="ghost" autoFocus onClick={() => setDialog(null)}>Cancel</Button>
          <Button variant="danger" icon="trash" onClick={() => { const p = dialog.path; setDialog(null); delPermanently(p); }}>Delete permanently</Button>
        </>}>It won't go to the Recycle Bin, and this can't be undone.</Dialog>
      )}
      {dialog?.kind === 'updates' && <UpdatesDialog onClose={() => setDialog(null)} beforeInstall={guard} />}
      {dialog?.kind === 'settings' && (
        <SettingsDialog onClose={() => setDialog(null)} theme={theme} onTheme={setTheme} film={film} onFilm={setFilm}
          prefs={prefs} onPrefs={setPrefs} onCheckUpdates={() => setDialog({ kind: 'updates' })} />
      )}
      {dialog?.kind === 'trash' && (
        <Dialog title={`Move ${baseName(dialog.path)} to the Recycle Bin?`} onCancel={() => setDialog(null)} actions={<>
          <span className="gz-spacer" />
          <Button variant="ghost" onClick={() => setDialog(null)}>Cancel</Button>
          <Button variant="primary" icon="trash" autoFocus onClick={() => { const p = dialog.path; setDialog(null); del(p); }}>Move to Recycle Bin</Button>
        </>}>You can restore it from the Recycle Bin, or press Ctrl+Z right after.</Dialog>
      )}
      {dialog?.kind === 'shortcuts' && (
        <Dialog title="Keyboard shortcuts" onCancel={() => setDialog(null)} actions={<><span className="gz-spacer" /><Button variant="primary" autoFocus onClick={() => setDialog(null)}>Done</Button></>}>
          <div className="app-keys">
            {SHORTCUTS.map(([a, keys]) => (
              <div key={a} className="app-keys-row"><span>{a}</span><span className="app-keys-k">
                {keys.split(' / ').map((g, i) => <span key={i}>{i > 0 && <span className="app-keys-or">/</span>}{g.split(', ').map((kk, j) => <span key={j}>{j > 0 && ' '}{/^[a-z]/.test(kk) ? <span className="app-keys-or">{kk}</span> : <Kbd keys={kk} />}</span>)}</span>)}
              </span></div>
            ))}
          </div>
        </Dialog>
      )}
    </div>
  );
}
