import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { getCurrentWebview } from '@tauri-apps/api/webview';
import { open as openDialog, save as saveDialog } from '@tauri-apps/plugin-dialog';
import {
  api, baseName, serveFolder, canEdit, canRotateOnDisk, Damaged, dirName, Entry, errText, ext, fileUrl, Folder, formatBytes, formatDate, inDir, Info,
  Keep, needsConvert, RAW, Rating, Sort, viewUrl,
} from './api';
import { Adjust, Edits, encode, hasGeometry, isDirty, NO_EDITS, Rect, reframe, renderGeometry, rotateRect, sameRect, saveableExt, turned, WHOLE } from './edit';
import { geometryMatrix, Mark, Tool } from './marks';
import { Stage, Shown, MIN_ZOOM, MAX_ZOOM } from './Stage';
import { Filmstrip, releaseThumbs } from './Filmstrip';
import { CropOverlay, centredRect } from './Crop';
import { MarksLayer, MarkupBar } from './Markup';
import { Compare } from './Compare';
import { ExportDialog } from './Export';
import { Histogram } from './Histogram';
import { UpdatesDialog, useAutoUpdateCheck } from './Updates';
import { isLightTheme, isTheme, SettingsDialog, SORTS, Theme } from './Settings';
import { loadPrefs, Prefs, savePrefs } from './prefs';
import { ProblemsDialog } from './Problems';
import { DamagedDialog } from './Damaged';
import { key, language, listed, num, sentence, sentences, setLanguage, t, tn } from './words';
import {
  Button, ContextMenu, Dialog, EmptyState, FileTitle, Icon, IconButton, Kbd, keyName, MenuItem, MetaList, Panel, PanelSection,
  SegmentedControl, Slider, Toast, Toolbar, ToolbarDivider, ZoomControl,
} from './ui';

type ToastState = { id: number; text: string; tone: 'success' | 'neutral' | 'danger'; icon?: Parameters<typeof Icon>[0]['name']; undo?: () => void; action?: { label: string; run: () => void }; ms?: number; rescue?: boolean };
type DialogState =
  | { kind: 'unsaved'; path: string; then: () => void }
  | { kind: 'lossy'; path: string; lost: string[]; then?: () => void }
  | { kind: 'delete'; path: string; noBin?: boolean }
  | { kind: 'shortcuts' }
  | { kind: 'updates' }
  | { kind: 'settings' }
  | { kind: 'problems' }
  | { kind: 'export' }
  | { kind: 'rejects'; paths: string[] }
  | { kind: 'trash'; path: string };
type Ratio = 'free' | 'original' | '1:1' | '4:3' | '16:9';
/** Which images ← and → go through. */
type Filter = 'all' | 'picks' | 'rejects' | 'unflagged' | 'rated' | 'stars3' | 'stars5';

const LOSSES: Record<string, string> = {
  video: key('the short video in it||one of the {things} saving would lose'), picture: key('a second picture inside it (often for HDR)||one of the {things} saving would lose'),
  info: key('some of its written information||one of the {things} saving would lose'), depth: key('its finest colours (more than 8 bits, or made for printing)||one of the {things} saving would lose'),
};

const OPEN_EXTENSIONS = ['jpg', 'jpeg', 'jfif', 'png', 'gif', 'webp', 'avif', 'bmp', 'ico', 'svg', 'tif', 'tiff', 'heic', 'heif', ...RAW];
const ZOOM_STEP = 1.25;
const NO_RATING: Rating = { flag: 0, stars: 0 };

const FILTERS: Array<[Filter, string]> = [
  ['all', key('All images')], ['picks', key('Picks')], ['rejects', key('Rejects')], ['unflagged', key('Not picked or rejected')],
  ['rated', key('Rated ★ and up')], ['stars3', key('Rated ★★★ and up')], ['stars5', key('Rated ★★★★★')],
];
const matches = (f: Filter, r: Rating = NO_RATING) =>
  f === 'all' || (f === 'picks' && r.flag === 1) || (f === 'rejects' && r.flag === 2) || (f === 'unflagged' && r.flag === 0)
  || (f === 'rated' && r.stars >= 1) || (f === 'stars3' && r.stars >= 3) || (f === 'stars5' && r.stars === 5);

const SHORTCUTS: Array<[string, string]> = [
  [key('Previous / next image'), '← / →'], [key('First / last image'), 'Home / End'], [key('Zoom in / out'), '+ / −, wheel'],
  [key('Fit to window / actual size'), '0 / 1'], [key('Rotate right / left'), 'R / Shift+R'], [key('Flip horizontal / vertical'), 'H / V'],
  [key('Edit panel / Info panel'), 'E / I'], [key('Crop'), 'C'], [key('Markup (draw, arrows, text, blur)'), 'M'], [key('Colour picker'), 'K'],
  [key('Save / Save as'), 'Ctrl+S / Ctrl+Shift+S'], [key('Export a copy (resize, convert)'), 'Ctrl+E'], [key('Undo / Redo'), 'Ctrl+Z / Ctrl+Y'],
  [key('Copy image (with edits) / file path'), 'Ctrl+C / Ctrl+Shift+C'], [key('Paste an image'), 'Ctrl+V'],
  [key('Pick / Reject / clear flag'), 'P / X / U'], [key('Stars'), 'Ctrl+1 … Ctrl+5, Ctrl+0 clears'], [key('Compare side by side'), 'S'],
  [key('Delete (to Recycle Bin)'), 'Delete'], [key('Delete permanently'), 'Shift+Delete'],
  [key('Fullscreen'), 'F / F11'], [key('Slideshow (Space pauses)'), 'F5'], [key('Show or hide filmstrip'), 'T'], [key('Keep on top'), 'Ctrl+T'],
  [key('Open'), 'Ctrl+O'], [key('Settings'), 'Ctrl+,'], [key('Keyboard shortcuts'), '?'], [key('Close panel, leave a mode, exit fullscreen'), 'Esc'],
];

/** What stands between the keys above. */
const KEY_WORDS: Record<string, string> = {
  wheel: key('wheel||of the mouse: zooms, like the keys + and −'), 'Ctrl+1 … Ctrl+5': key('Ctrl+1 … Ctrl+5||keys that give stars'), 'Ctrl+0 clears': key('Ctrl+0 clears||takes the stars away'),
};
/** What a photo says about itself: the names from src-tauri/src/lib.rs. */
const EXIF: Record<string, string> = {
  Location: key('Location||where a photo was taken'), Camera: key('Camera'), Lens: key('Lens'), Exposure: key('Exposure'), 'Focal length': key('Focal length'), Taken: key('Taken||when a photo was taken'),
};
/** "2026-12-12 16:40:05" */
const taken = (v: string) => {
  const [y, m, d, h, min, s] = v.split(/\D+/).map(Number);
  const at = new Date(y, m - 1, d, h, min, s);
  return language() === 'en' || !/^\d{4}\D\d\d\D\d\d \d\d:\d\d:\d\d$/.test(v) || isNaN(+at) || at.getMonth() !== m - 1 ? v : at.toLocaleString(language(), { dateStyle: 'medium', timeStyle: 'medium' });
};

const ls = {
  get: <T,>(k: string, d: T): T => { try { const v = localStorage.getItem('gazou.' + k); return v == null ? d : JSON.parse(v); } catch { return d; } },
  set: (k: string, v: unknown) => localStorage.setItem('gazou.' + k, JSON.stringify(v)),
};
/** The damaged files with picks and stars that someone was already told about (ls 'toldDamaged'). */
const damagedKey = (d: Damaged) => `${d.written} ${baseName(d.path)}`;
const dirKey = (d: string) => d.replace(/[\\/]+$/, '').toLowerCase();

/** Moves a menu back into the window: how wide and tall it is depends on the language. */
function keepInside(el: HTMLElement | null) {
  if (!el) return;
  const r = el.getBoundingClientRect(), over = (end: number, room: number) => Math.max(0, end - (room - 8));
  if (over(r.right, window.innerWidth)) el.style.left = `${Math.max(8, r.left - over(r.right, window.innerWidth))}px`;
  if (over(r.bottom, window.innerHeight)) el.style.top = `${Math.max(8, r.top - over(r.bottom, window.innerHeight))}px`;
}

export default function App() {
  const [prefs, setPrefsState] = useState<Prefs>(loadPrefs);
  const setPrefs = (u: Prefs | ((p: Prefs) => Prefs)) => setPrefsState((old) => { const n = typeof u === 'function' ? u(old) : u; savePrefs(old, n); return n; });
  const sort: Sort = { by: prefs.sortBy, desc: prefs.sortDesc };
  const sortRef = useRef(sort);
  sortRef.current = sort;

  // Every image in the folder, and the ones ← and → go through (after the filter).
  const [allFiles, setAllFiles] = useState<Entry[]>([]);
  const [curPath, setCurPath] = useState('');
  const [folder, setFolder] = useState('');
  const [loading, setLoading] = useState(true);
  const [opening, setOpening] = useState<string | null>(null);
  const [ratings, setRatings] = useState<Record<string, Rating>>({});
  const [filter, setFilter] = useState<Filter>('all');
  const ratingOf = (e: Entry | undefined) => (e && ratings[e.name.toLowerCase()]) || NO_RATING;
  const files = useMemo(() => (filter === 'all' ? allFiles : allFiles.filter((f) => matches(filter, ratings[f.name.toLowerCase()]))), [allFiles, filter, ratings]);
  const found = files.findIndex((f) => f.path === curPath);
  // The current image left the list (deleted, filtered out): its neighbour takes over.
  const lastIndex = useRef(0);
  const index = found >= 0 ? found : Math.min(lastIndex.current, files.length - 1);
  if (found >= 0) lastIndex.current = found;
  const current: Entry | undefined = index >= 0 ? files[index] : undefined;
  useEffect(() => {
    if (found >= 0) return;
    // Edits belong to the image they were made on, never to its neighbour. Also when it was the last one in the list.
    if (curPath && editingRef.current) {
      // The decoded picture and the edits stay in memory for a while, so they can still be saved elsewhere.
      const o = original.current, kept = savedEdits();
      resetEdits();
      if (o && o.el.complete && o.el.naturalWidth) offerCopy(curPath, o.el, kept);
      else say(t("{name} isn't in this folder any more, so your unsaved changes to it are gone too.", { name: baseName(curPath) }), 'danger');
    }
    if (current) setCurPath(current.path);
  }, [found, current?.path]); // eslint-disable-line react-hooks/exhaustive-deps
  const curKey = current ? `${current.path}|${current.modified}` : '';
  const filesRef = useRef(allFiles);
  filesRef.current = allFiles;

  const [zoom, setZoom] = useState<number | null>(null);
  const [scale, setScale] = useState(1);
  // The current image's URL, with the file (path and version) it belongs to: for a moment after
  // moving to another image it is still the previous one's.
  const [base, setBase] = useState<{ key: string; url: string } | null>(null);
  const [viewError, setViewError] = useState<string | null>(null);
  const original = useRef<Shown | null>(null);
  const [originalReady, setOriginalReady] = useState(0);

  // Rotation that is shown immediately and written to disk a moment later (several presses → one write).
  // `turns`: all the turns asked for. `sent`: how many of them have gone to be written. `drawn`: how
  // many the image on screen already has in it. `baked`: how many the written file has, whose
  // version (`awaiting`) isn't on screen yet.
  const [visualTurns, setVisualTurns] = useState<{ path: string; turns: number; sent: number; drawn: number; baked: number; awaiting?: number } | null>(null);
  const visualRef = useRef(visualTurns);
  visualRef.current = visualTurns;
  const rotateTimer = useRef<number>();
  // Rotations are written one after another. Anything else that touches the file waits for them.
  const writes = useRef<{ last: Promise<void>; running: number }>({ last: Promise.resolve(), running: 0 });
  // Counts changes Gazou makes to the list, so a listing from before one isn't used after it.
  const changes = useRef(0);

  const [edits, setEdits] = useState<Edits>(NO_EDITS);
  const history = useRef<{ undo: Edits[]; redo: Edits[]; lastKey: string; lastAt: number }>({ undo: [], redo: [], lastKey: '', lastAt: 0 });
  const [working, setWorking] = useState<string | null>(null);
  const [cropMode, setCropMode] = useState(false);
  const [cropRect, setCropRect] = useState<Rect>(WHOLE);
  const [cropRatio, setCropRatio] = useState<Ratio>('free');
  const [saving, setSaving] = useState(false);
  // Markup: the tool in use (null: not drawing).
  const [markTool, setMarkTool] = useState<Tool | null>(null);
  const lastTool = useRef<Tool>('pen');
  const [compare, setCompare] = useState<{ pinned: string } | null>(null);
  const [picker, setPicker] = useState(false);

  const [panel, setPanel] = useState<'edit' | 'info' | null>(null);
  const [info, setInfo] = useState<Info | null>(null);
  const [film, setFilm] = useState<boolean>(() => ls.get('filmstrip', true));
  const [theme, setTheme] = useState<Theme>(() => { const t = ls.get<unknown>('theme', 'dark'); return isTheme(t) ? t : 'dark'; });
  const [systemLight, setSystemLight] = useState(() => matchMedia('(prefers-color-scheme: light)').matches);
  const shownTheme = theme === 'system' ? (systemLight ? 'light' : 'dark') : theme;
  const [onTop, setOnTop] = useState<boolean>(() => ls.get('onTop', false));
  const [fullscreen, setFullscreen] = useState(false);
  const [idle, setIdle] = useState(false);
  const [slideshow, setSlideshow] = useState<{ paused: boolean } | null>(null);
  const [toast, setToast] = useState<ToastState | null>(null);
  const [menu, setMenu] = useState<{ x: number; y: number; items: MenuItem[] } | null>(null);
  const [dialog, setDialog] = useState<DialogState | null>(null);
  // A folder refresh can move to a neighbour while the question is open.
  useEffect(() => {
    if ((dialog?.kind === 'unsaved' || dialog?.kind === 'lossy') && dialog.path !== current?.path) setDialog(null);
  }, [dialog, current?.path]);
  // Damaged files with picks and stars, until someone has closed the dialog that says so.
  const [damaged, setDamaged] = useState<Damaged[]>([]);
  const tellDamaged = !dialog && damaged.length > 0;
  const damagedLater = useRef(new Set<string>());
  const toldDamaged = () => {
    ls.set('toldDamaged', [...new Set([...ls.get<string[]>('toldDamaged', []), ...damaged.map(damagedKey)])].slice(-50));
    setDamaged([]);
  };
  const [dragOver, setDragOver] = useState(false);
  const [recent, setRecent] = useState<string[]>(() => ls.get('recent', []));
  const [paths, setPaths] = useState<{ pasted: string; pictures: string | null }>({ pasted: '', pictures: null });
  useEffect(() => { api.appPaths().then(setPaths).catch(() => {}); }, []);
  useEffect(() => { api.wantsSettings().then((y) => { if (y) setDialog({ kind: 'settings' }); }).catch(() => {}); }, []);

  const dirty = isDirty(edits);
  // A crop frame that was drawn but not confirmed is lost like any other edit. An untouched one isn't one.
  const framed = cropMode && !sameRect(cropRect, edits.crop ?? WHOLE);
  const unsaved = dirty || framed;
  const unsavedRef = useRef(false);
  unsavedRef.current = unsaved;
  const editing = dirty || cropMode;
  const editingRef = useRef(false);
  editingRef.current = editing;
  const shownRef = useRef({ filter, curPath, files });
  shownRef.current = { filter, curPath, files };
  const path = current?.path ?? '';
  const pastedRef = useRef('');
  pastedRef.current = paths.pasted;
  const isPasted = (p: string) => !!paths.pasted && dirKey(dirName(p)) === dirKey(paths.pasted);

  /* ---------- toasts ---------- */
  const toastTimer = useRef<number>();
  // The last undoable file action (rotation, delete) stays undoable with Ctrl+Z after its toast is gone.
  const lastUndo = useRef<(() => void) | null>(null);
  const [, redraw] = useState(0);
  const say = useCallback((text: string, tone: ToastState['tone'] = 'neutral', icon?: ToastState['icon'], undo?: () => void) => {
    let wrapped: (() => void) | undefined;
    if (undo) {
      wrapped = () => { if (lastUndo.current === wrapped) lastUndo.current = null; undo(); };
      lastUndo.current = wrapped;
    }
    setToast({ id: Date.now(), text, tone, icon, undo: wrapped });
  }, []);
  const armToast = (ms: number) => { clearTimeout(toastTimer.current); toastTimer.current = window.setTimeout(() => setToast(null), ms); };
  useEffect(() => { if (toast) armToast(toast.ms ?? (toast.action ? 9000 : toast.tone === 'danger' ? 6000 : 4000)); }, [toast]);

  /* ---------- updates: a quiet daily check ---------- */
  useAutoUpdateCheck((latest) => setToast({
    id: Date.now(), text: t('Gazou {version} is available', { version: latest }), tone: 'neutral', icon: 'download',
    action: { label: t('View||button: opens the page about the update'), run: () => setDialog({ kind: 'updates' }) },
  }));

  /* ---------- said once after Gazou ended without closing ---------- */
  useEffect(() => {
    const ask = () => api.endedBadly().then((who) => {
      if (who) setToast({ id: Date.now(), text: who === 'last' ? t('Gazou ended without closing last time.') : t('Another Gazou window ended without closing.'), tone: 'neutral', action: { label: t('Look||button: opens the list of problems'), run: () => setDialog({ kind: 'problems' }) } });
    }, () => {});
    ask();
    // Another window's end is heard of later, so it's said when someone is back at this one.
    const un = getCurrentWindow().onFocusChanged(({ payload }) => { if (payload) ask(); });
    return () => { un.then((f) => f()); };
  }, []);

  /* ---------- opening ---------- */
  // Writes a rotation that is still waiting for its short delay (set further down).
  const flushRotation = useRef<() => Promise<void>>(async () => {});
  // guard (further down) asks before unsaved edits are dropped; for handlers made once at mount.
  const guardRef = useRef<(then: () => void) => void>((then) => then());
  // The folder last opened, set as soon as it's opened (state only catches up on the next render).
  const openedFolder = useRef('');
  // Picks and stars are shown at once and saved behind it, one change after the other. Other Gazou windows
  // change them too, so what is really in the file is read again after that.
  // `asked` counts reads and changes, `failed` the changes that couldn't be saved.
  const marksQueue = useRef<{
    last: Promise<unknown>; waiting: number; asked: number; failed: number; corrected: number; error?: unknown; unread?: string; read?: { at: string; marks: Record<string, Rating> };
  }>({ last: Promise.resolve(), waiting: 0, asked: 0, failed: 0, corrected: 0 });
  const readMarks = useCallback(async () => {
    const q = marksQueue.current, n = ++q.asked, at = openedFolder.current, failed = q.failed;
    if (q.waiting) return; // read when those are done
    try {
      const r = await api.ratings(at);
      q.unread = undefined; q.read = { at, marks: r.marks };
      const told = ls.get<string[]>('toldDamaged', []);
      setDamaged((old) => {
        const now = r.damaged.filter((d) => !told.includes(damagedKey(d)) && !damagedLater.current.has(damagedKey(d)));
        return now.length || old.length ? now : old;
      });
    } catch (e) {
      // Said once for a folder, not each time someone comes back to this window.
      if (q.unread !== at && failed === q.corrected) say(errText(e), 'danger');
      q.unread = at;
      if (failed === q.corrected) return;
      // What couldn't be saved mustn't stay on screen: back to what was read last.
      if (q.read?.at !== at) q.read = { at, marks: {} };
    }
    if (n !== q.asked || at !== openedFolder.current) return; // something changed meanwhile
    q.corrected = failed;
    const marks = { ...q.read.marks };
    const { filter, curPath } = shownRef.current, key = baseName(curPath).toLowerCase();
    const keep = editingRef.current && filter !== 'all';
    setRatings((old) => {
      // The image being edited stays in the filtered list until that is done.
      if (keep && !matches(filter, marks[key])) { if (old[key]) marks[key] = old[key]; else delete marks[key]; }
      return JSON.stringify(old) === JSON.stringify(marks) ? old : marks;
    });
  }, [say]);
  /** `matters`: false if nobody loses anything when it fails. */
  const changeMarks = <T,>(job: () => Promise<T>, matters = true): Promise<T> => {
    const q = marksQueue.current;
    q.waiting++; q.asked++;
    const run = q.last.then(job);
    q.last = run.then(() => {}, (e) => { if (matters) { q.failed++; q.error = e; } }).then(() => { if (!--q.waiting) readMarks(); });
    return run;
  };
  /** What was just saved counts as read: the next read may fail. */
  const marksKnown = (p: string, r: Rating) => {
    const { read } = marksQueue.current;
    if (read && dirKey(read.at) === dirKey(dirName(p))) read.marks = { ...read.marks, [baseName(p).toLowerCase()]: r };
  };
  /** Waits until every pick and star is saved. If one couldn't be, it says so with this advice, and gives false. */
  const marksSaved = async (advice: string) => {
    const q = marksQueue.current, failed = q.failed;
    const slow = window.setTimeout(() => say(t('Saving your picks and stars…')), 500);
    while (q.waiting) await q.last;
    clearTimeout(slow);
    if (q.failed === failed) return true;
    say(sentences(sentence(errText(q.error)), advice), 'danger');
    return false;
  };
  const marksSavedRef = useRef(marksSaved);
  marksSavedRef.current = marksSaved;
  useEffect(() => { if (!editing) readMarks(); }, [editing, readMarks]);
  useEffect(() => {
    const un = getCurrentWindow().onFocusChanged(({ payload }) => { if (payload) readMarks(); });
    return () => { un.then((f) => f()); };
  }, [readMarks]);

  // A slow drive may answer after something else was opened. Only what was asked for last is shown.
  const opens = useRef(0);
  const openFolder = useCallback(async (listing: Promise<Folder | null>) => {
    const n = ++opens.current;
    try {
      const f = await listing;
      if (!f || n !== opens.current) return;
      if (!f.files.length) { say(t('No images in that folder.'), 'danger'); return; }
      // Asked here again: a slow drive leaves time to begin an edit meanwhile.
      guardRef.current(() => {
        leaveImage();
        serveFolder(f);
        setLoading(false);
        setAllFiles(f.files); setCurPath(f.files[f.index].path); setFolder(f.folder); setFilter('all');
        openedFolder.current = f.folder;
        setZoom(null); setEdits(NO_EDITS); setCropMode(false); setMarkTool(null); setCompare(null); setMenu(null);
        history.current = { undo: [], redo: [], lastKey: '', lastAt: 0 };
        setRatings({});
        readMarks();
        // The Pasted working folder isn't worth listing under Recent.
        if (!pastedRef.current || dirKey(f.folder) !== dirKey(pastedRef.current)) {
          const r = [f.folder, ...ls.get<string[]>('recent', []).filter((x) => x.toLowerCase() !== f.folder.toLowerCase())].slice(0, 5);
          ls.set('recent', r); setRecent(r);
        }
      });
    } catch (e) {
      if (n === opens.current) say(errText(e), 'danger');
    }
  }, [say]); // eslint-disable-line react-hooks/exhaustive-deps
  const openPath = useCallback((p: string) => openFolder(api.listFolder(p, sortRef.current)), [openFolder]);

  const takeList = (f: Folder) => {
    serveFolder(f);
    setAllFiles((old) => {
      const had = new Map(old.map((x) => [x.path, x]));
      // Unchanged files keep their entry. (So does one whose version newVersion had to nudge on.)
      const next = f.files.map((x) => {
        const o = had.get(x.path);
        // Keep the decoded original while editing. Save checks its stamp again on disk.
        if (o && editingRef.current && o.path === shownRef.current.curPath) return o;
        return o && o.stamp === x.stamp && o.size === x.size && o.modified >= x.modified && o.modified - x.modified < 10 ? o : x;
      });
      return next.length === old.length && next.every((x, i) => x === old[i]) ? old : next;
    });
  };
  /** Lists the folder again (new files, a new order) without leaving the current image. */
  const refreshList = useCallback(async () => {
    if (!folder) return;
    try {
      let f!: Folder, n: number;
      const list = async () => { do { n = changes.current; f = await api.listFolder(folder, sortRef.current); } while (n !== changes.current); };
      await list();
      // A program that is just replacing the file can leave it missing for a moment. Its edits would go with it.
      const { curPath } = shownRef.current;
      if (editingRef.current && !f!.files.some((x) => x.path === curPath)) { await new Promise((r) => setTimeout(r, 500)); await list(); }
      if (dirKey(openedFolder.current) !== dirKey(f.folder)) return; // another folder was opened meanwhile
      takeList(f);
    } catch { /* the folder may be gone; keep what we have */ }
  }, [folder]);
  useEffect(() => { refreshList(); }, [prefs.sortBy, prefs.sortDesc]); // eslint-disable-line react-hooks/exhaustive-deps
  /** The order by date taken opens every file, so that list is only read again if a file came, went or changed. */
  const refreshIfNew = useCallback(async () => {
    if (!folder) return;
    if (sortRef.current.by === 'taken') {
      const now = await api.listFolder(folder, { by: 'name', desc: false }).catch(() => null);
      const had = new Map(filesRef.current.map((f) => [f.path, f.stamp]));
      if (!now || (now.files.length === had.size && now.files.every((f) => had.get(f.path) === f.stamp))) return;
    }
    refreshList();
  }, [folder, refreshList]);
  // Back from another window (File Explorer, an editor): pick up new files and Explorer's order.
  useEffect(() => {
    const un = getCurrentWindow().onFocusChanged(({ payload }) => { if (payload) refreshIfNew(); });
    return () => { un.then((f) => f()); };
  }, [refreshIfNew]);

  const pickFile = useCallback(async () => {
    const p = await openDialog({ multiple: false, directory: false, filters: [{ name: t('Images'), extensions: OPEN_EXTENSIONS }] });
    if (typeof p === 'string') openPath(p);
  }, [openPath]);

  const draggingOut = useRef(false);
  useEffect(() => {
    const win = getCurrentWindow();
    performance.mark('gz-mounted');
    // public/early.js has started loading the launch image already, and is listing its folder.
    // Show the image first, as a folder of one, then the whole folder once it's listed.
    const early = (window as { __gazouEarly?: { folder: Promise<Folder | null>; entry?: Promise<Folder | null> } }).__gazouEarly;
    const listing = early ? early.folder : api.launchPath().then((p) => (p ? api.listFolder(p, sortRef.current) : null));
    const first = early?.entry ? early.entry.catch(() => null).then((f) => f ?? listing) : listing;
    // The window is shown from here only, once. A first picture that is slow to come (a network drive
    // that doesn't answer) never keeps it hidden: after 3 seconds it shows, still loading.
    let shown = false;
    const reveal = () => { if (shown) return; shown = true; api.showMain().then(setFullscreen).catch(() => { win.show(); win.setFocus(); }); };
    const late = setTimeout(reveal, 3000);
    const show = () => { clearTimeout(late); setLoading(false); performance.mark('gz-listed'); reveal(); };
    api.launchPath().then((p) => { if (p) setOpening(p); }, () => {});
    const launched = first.catch(async (e) => {
      const p = await api.launchPath().catch(() => null);
      throw p ? t("Couldn't open {file}. The computer or drive it's on didn't answer, or the picture isn't there any more.", { file: p }) : e;
    });
    openFolder(launched).finally(show);
    first.then((one) => {
      if (!one) return;
      listing.then(async (listed) => {
        if (!listed || listed === one) return;
        // Turned or deleted meanwhile: that list is from before it.
        let all = listed, n = 0;
        while (n !== changes.current) { n = changes.current; all = await api.listFolder(one.folder, sortRef.current); }
        // Still on the launch folder (nothing else opened meanwhile): fill it in, staying on the image.
        if (!all.files.length || dirKey(all.folder) !== dirKey(one.folder) || dirKey(openedFolder.current) !== dirKey(all.folder)) return;
        takeList(all);
        // If it was deleted, on to its neighbour.
        const { files, index } = listed;
        const near = [...files.slice(index + 1), ...files.slice(0, index).reverse()].find((x) => all.files.some((f) => f.path === x.path));
        setCurPath((p) => {
          if (!p) return near?.path ?? p;
          const name = baseName(p);
          return (all.files.find((x) => x.name === name) ?? all.files.find((x) => x.name.toLowerCase() === name.toLowerCase()))?.path ?? p;
        });
      }).catch(() => {});
    }, () => {});
    const un = getCurrentWebview().onDragDropEvent((e) => {
      if (draggingOut.current) return; // our own drag passing over the window
      const t = e.payload.type;
      if (t === 'enter' || t === 'over') setDragOver(true);
      else if (t === 'drop') { setDragOver(false); const p = e.payload.paths[0]; if (p) guardRef.current(() => openPath(p)); }
      else setDragOver(false);
    });
    return () => { clearTimeout(late); un.then((f) => f()); };
  }, [openPath]); // eslint-disable-line react-hooks/exhaustive-deps

  useEffect(() => { document.documentElement.dataset.theme = shownTheme; ls.set('theme', theme); }, [theme, shownTheme]);
  useEffect(() => { api.setTitleBar(getComputedStyle(document.documentElement).getPropertyValue('--canvas').trim()).catch(() => {}); }, [shownTheme]);
  useEffect(() => {
    const mq = matchMedia('(prefers-color-scheme: light)');
    const on = () => setSystemLight(mq.matches);
    mq.addEventListener('change', on);
    return () => mq.removeEventListener('change', on);
  }, []);
  useEffect(() => { ls.set('filmstrip', film); }, [film]);
  useEffect(() => { ls.set('onTop', onTop); getCurrentWindow().setAlwaysOnTop(onTop).catch(() => {}); }, [onTop]);
  useEffect(() => {
    getCurrentWindow().setTitle(current ? `${current.name}${dirty ? ' •' : ''} — Gazou` : 'Gazou');
  }, [current?.name, dirty]); // eslint-disable-line react-hooks/exhaustive-deps

  /* ---------- the current image's URL (TIFF, HEIC and RAW through a converted copy) ---------- */
  useEffect(() => {
    let live = true;
    original.current = null;
    setWorking(null);
    if (!current) { setBase(null); setViewError(null); return; }
    setViewError(null);
    const key = curKey;
    if (needsConvert(current.path)) viewUrl(current).then((url) => live && setBase({ key, url }), (e) => { if (live) { setViewError(errText(e)); api.notShown(); } });
    else setBase({ key, url: fileUrl(current.path, current.modified) });
    return () => { live = false; };
  }, [current?.path, current?.modified]); // eslint-disable-line react-hooks/exhaustive-deps

  // Decode the neighbours ahead of time so ← and → are instant, but only once the current image
  // is on screen (or has failed), so they never compete with it.
  const baseSrc = base?.url ?? null;
  const baseFresh = !!base && base.key === curKey;
  const [settledSrc, setSettledSrc] = useState<string | null>(null);
  const settled = !current || !!viewError || (baseFresh && settledSrc === baseSrc);
  useEffect(() => { if (settled && baseSrc) releaseThumbs(); }, [settled, baseSrc]);
  useEffect(() => {
    if (!settled) return;
    let stop = false;
    const ims: HTMLImageElement[] = [];
    // One at a time, so they don't slow each other down: next, previous, the one after. Then
    // touch "next" again: big photos can overflow the decoded-image cache, and the least recently
    // used one goes first, so this keeps the likeliest next image. Files that need converting
    // (HEIC, RAW, TIFF) are converted ahead too.
    (async () => {
      for (const d of [1, -1, 2]) {
        const f = files[index + d];
        if (stop) return;
        if (!f) continue;
        const url = await viewUrl(f).catch(() => null);
        if (!url || stop) continue;
        const im = new Image();
        im.decoding = 'async';
        im.crossOrigin = 'anonymous';
        im.src = url;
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
  /** False for files that can't be displayed (damaged, missing codec): image actions are off. */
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
    setVisualTurns((v) => {
      if (!v || v.awaiting == null || !s || s.src !== baseSrc || !current || current.path !== v.path || current.modified !== v.awaiting) return v;
      return v.turns === v.baked ? null : { ...v, drawn: v.baked, awaiting: undefined };
    });
  }, [baseSrc, current]);

  /* ---------- edits with undo/redo ---------- */
  // A rotation of a file Gazou can't rotate on disk (HEIC, RAW) is only on screen until another
  // edit starts: then it becomes part of the edits, so it's saved with them.
  const pathRef = useRef(path);
  pathRef.current = path;
  const screenTurns = () => {
    const v = visualRef.current;
    return v && v.path === pathRef.current && !canRotateOnDisk(v.path) ? v.turns : 0;
  };
  const applyEdit = useCallback((next: Edits | ((e: Edits) => Edits), key = 'step') => {
    const adopt = screenTurns();
    if (adopt) setVisualTurns(null);
    setEdits((prev) => {
      const from = adopt ? turned(prev, adopt) : prev;
      const n = typeof next === 'function' ? next(from) : next;
      const h = history.current;
      const now = Date.now();
      // A turn that was only on screen is a step of its own.
      if (adopt && key !== 'adopt') h.undo.push(prev, from);
      // A slider that is being moved is one step.
      else if (key === 'step' || key !== h.lastKey || now - h.lastAt > 700) h.undo.push(prev);
      h.lastKey = key; h.lastAt = now; h.redo = [];
      return n;
    });
  }, []); // eslint-disable-line react-hooks/exhaustive-deps
  const resetEdits = useCallback(() => {
    setEdits(NO_EDITS); setCropMode(false); setMarkTool(null);
    history.current = { undo: [], redo: [], lastKey: '', lastAt: 0 };
  }, []);
  /** The edits as they'd be saved now: a crop being drawn, and a rotation only on screen. */
  const savedEdits = (): Edits => {
    const e = cropMode ? { ...edits, crop: cropRect } : edits;
    const t = screenTurns();
    return t ? turned(e, t) : e;
  };
  const edited = dirty || cropMode || screenTurns() !== 0;
  /** One step back, or forward again. An open crop frame stays around the same part of the picture. */
  const step = (from: Edits[], to: Edits[]) => {
    const next = from.pop();
    if (!next) return false;
    to.push(edits); setEdits(next); setCropRect((r) => reframe(r, edits, next));
    history.current.lastKey = '';
    return true;
  };
  const undo = () => step(history.current.undo, history.current.redo);

  /* ---------- navigation (asks first when there are unsaved edits) ---------- */
  const guard = useCallback((then: () => void) => {
    if (unsaved && current) setDialog({ kind: 'unsaved', path: current.path, then });
    else then();
  }, [unsaved, current]);
  guardRef.current = guard;

  /** Writes a waiting rotation, and forgets how it looked on screen. */
  const leaveImage = () => {
    flushRotation.current();
    setVisualTurns((v) => (v && canRotateOnDisk(v.path) ? null : v));
  };
  const moveTo = useCallback((p: string) => {
    leaveImage();
    setCurPath(p); setZoom(null); resetEdits(); setMenu(null);
  }, [resetEdits]);
  const goTo = useCallback((i: number) => {
    if (!files.length) return;
    const n = Math.max(0, Math.min(files.length - 1, i));
    if (n === index) return;
    guard(() => moveTo(files[n].path));
  }, [files, index, guard, moveTo]);

  /* ---------- rotation ---------- */
  // Image URLs carry the file's modified time, so a changed file must get a new one even where the
  // file system keeps times coarsely (FAT32: 2 s) and the save landed in the same tick.
  const newVersion = <T extends { modified: number }>(p: string, saved: T): T => {
    const was = filesRef.current.find((f) => f.path === p)?.modified ?? 0;
    return saved.modified > was ? saved : { ...saved, modified: was + 1 };
  };
  /** Turns the file once any earlier rotation has been written. */
  const writeRotation = useCallback((p: string, turns: number) => {
    const w = writes.current;
    w.running++;
    const done = w.last.then(async () => {
      const saved = newVersion(p, await api.rotateFile(p, turns));
      changes.current++;
      setAllFiles((fs) => fs.map((f) => (f.path === p ? { ...f, modified: saved.modified, size: saved.size, stamp: saved.stamp } : f)));
      return saved;
    }).finally(() => { w.running--; });
    w.last = done.then(() => {}, () => {});
    return done;
  }, []);
  const commitRotation = useCallback(async () => {
    const v = visualRef.current;
    if (!v || !canRotateOnDisk(v.path)) return;
    const p = v.path, upTo = v.turns;
    const n = (((upTo - v.sent) % 4) + 4) % 4;
    // Turned all the way round: nothing to write.
    const next = n ? { ...v, sent: upTo } : v.sent === v.drawn ? null : { ...v, turns: v.sent };
    visualRef.current = next; setVisualTurns(next);
    if (!n) return;
    try {
      const saved = await writeRotation(p, n);
      setVisualTurns((x) => (x?.path === p ? { ...x, baked: upTo, awaiting: saved.modified } : x));
      say(t('Rotated and saved'), 'success', 'check', () => { writeRotation(p, 4 - n).then(() => say(t('Turned {name} back', { name: baseName(p) }), 'success', 'check'), (e) => say(errText(e), 'danger')); });
    } catch (e) {
      setVisualTurns((x) => (x?.path === p ? null : x));
      say(errText(e), 'danger');
    }
  }, [say, writeRotation]);

  flushRotation.current = async () => {
    if (rotateTimer.current) {
      clearTimeout(rotateTimer.current); rotateTimer.current = undefined;
      await commitRotation();
    }
    await writes.current.last;
  };

  const rotate = useCallback((d: 1 | -1) => {
    if (!current || !showingRef.current) return;
    const p = current.path;
    const onDisk = canRotateOnDisk(p);
    // Part of the edits: while editing, or when rotations aren't saved straight away.
    if (canEdit(p) && (dirty || cropMode || markTool || (onDisk && !prefs.autoSaveRotation))) {
      applyEdit((e) => turned(e, d));
      if (cropMode) setCropRect((r) => rotateRect(r, d));
      return;
    }
    if (!onDisk) say(canEdit(p) ? t("Rotation isn't saved for {type} files. Save as… keeps a rotated copy.", { type: ext(p).toUpperCase() }) : t("Rotation isn't saved for {type} files.", { type: ext(p).toUpperCase() }), 'neutral', 'info');
    const v = visualRef.current;
    const next = v && v.path === p ? { ...v, turns: v.turns + d } : { path: p, turns: d, sent: 0, drawn: 0, baked: 0 };
    visualRef.current = next; setVisualTurns(next);
    if (!onDisk) return;
    clearTimeout(rotateTimer.current);
    rotateTimer.current = window.setTimeout(() => { rotateTimer.current = undefined; commitRotation(); }, 450);
  }, [current, dirty, cropMode, markTool, applyEdit, commitRotation, say, prefs.autoSaveRotation]);

  const flip = useCallback((axis: 'h' | 'v') => {
    if (!current || !showingRef.current) return;
    if (!canEdit(current.path)) { say(t("Flipping isn't available for this file type."), 'neutral', 'info'); return; }
    applyEdit((e) => {
      const c = e.crop;
      if (axis === 'h') return { ...e, flipH: !e.flipH, crop: c && { ...c, x: 1 - c.x - c.w } };
      return { ...e, flipV: !e.flipV, crop: c && { ...c, y: 1 - c.y - c.h } };
    });
    if (cropMode) setCropRect((c) => (axis === 'h' ? { ...c, x: 1 - c.x - c.w } : { ...c, y: 1 - c.y - c.h }));
    setPanel('edit');
  }, [current, cropMode, applyEdit, say]);

  /** A rotation still being written must land before editing starts from the file. */
  const rotationBusy = () => {
    const v = visualRef.current;
    if (!v || v.path !== path) return false;
    if (!canRotateOnDisk(path)) { if (v.turns) applyEdit((e) => e, 'adopt'); return false; }
    flushRotation.current();
    say(t('Saving the rotation first. Try again in a moment.'), 'neutral', 'info');
    return true;
  };

  /* ---------- crop ---------- */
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
    if (!current || !showingRef.current || compare) return;
    if (!canEdit(current.path)) { say(t("Cropping isn't available for this file type."), 'neutral', 'info'); return; }
    if (rotationBusy()) return;
    setPanel('edit'); setMarkTool(null);
    setCropRect(edits.crop ?? WHOLE);
    setCropMode(true); setZoom(null);
  };
  const applyCrop = () => {
    applyEdit((e) => ({ ...e, crop: sameRect(cropRect, WHOLE) ? null : cropRect }), 'crop');
    setCropMode(false); setZoom(null);
  };
  const setRatio = (r: Ratio) => { setCropRatio(r); setCropRect(centredRect(ratioValue(r), geomAspect())); };

  /* ---------- markup ---------- */
  const startMarkup = () => {
    if (!current || !showingRef.current || compare) return;
    if (!canEdit(current.path)) { say(t("Markup isn't available for {type} files.", { type: ext(current.path).toUpperCase() }), 'neutral', 'info'); return; }
    if (rotationBusy()) return;
    if (cropMode) applyCrop();
    setPicker(false);
    setMarkTool(lastTool.current);
  };
  const chooseTool = (t: Tool) => { lastTool.current = t; setMarkTool(t); };
  const addMark = (m: Mark) => applyEdit((e) => ({ ...e, marks: [...e.marks, m] }), 'mark-' + m.id);
  const removeMark = (id: number) => applyEdit((e) => ({ ...e, marks: e.marks.filter((m) => m.id !== id) }), 'erase-' + id);

  /* ---------- saving ---------- */
  const savedRef = useRef(savedEdits);
  savedRef.current = savedEdits;
  const saveRun = useRef<Promise<boolean> | null>(null);
  // A picture that was edited further while it was saved. The edits belong to the picture as it was before, so
  // that one stays on screen, and the saved one is shown once they are gone.
  const unseen = useRef<{ path: string; modified: number } | null>(null);
  useEffect(() => {
    const u = unseen.current;
    if (editing || !u) return;
    unseen.current = null;
    resetEdits();
    setAllFiles((fs) => fs.map((f) => (f.path === u.path ? { ...f, modified: u.modified } : f)));
  }, [editing, resetEdits]);
  // Another photo put in this one's place can have the same size and times, but not the same number.
  const number = useRef({ path: '', stamp: '', id: '' });
  useEffect(() => {
    if (!current) return;
    const { path, stamp } = current;
    api.fileId(path).then((id) => { if (pathRef.current === path) number.current = { path, stamp, id }; }).catch(() => {});
  }, [current?.path, current?.stamp]); // eslint-disable-line react-hooks/exhaustive-deps
  // Pictures whose file may lose something when it's saved over. Asked once for each.
  const agreed = useRef(new Set<string>());
  /** True if everything is saved. False also if more was edited while it saved, or if there's a question first,
   * which goes on with `then`. */
  const doSave = useCallback(async (target?: string, then?: () => void): Promise<boolean> => {
    const o = original.current;
    if (!current || !o) return false;
    // The image on screen is from before the rotation: saving it would undo that.
    if (canRotateOnDisk(path) && rotationBusy()) return false;
    const to = target ?? current.path;
    const toExt = ext(to);
    if (!saveableExt(toExt)) { say(t("Can't save as .{ext}. Choose JPEG, PNG, WebP, BMP or TIFF.", { ext: toExt }), 'danger'); return false; }
    // Ctrl+S held down: the first one saves.
    if (saveRun.current && !target) return saveRun.current;
    if (saveRun.current) { say(t('Still saving. Try again in a moment.'), 'neutral', 'info'); return false; }
    const run = async () => {
      try {
        const over = to.toLowerCase() === current.path.toLowerCase();
        const { path: at, stamp, id } = number.current;
        const from = id && at === current.path && stamp === current.stamp ? { ...current, stamp: `${stamp} ${id}` } : current;
        const { lost, lossless } = over ? await api.wouldLose(from) : { lost: [], lossless: false };
        if (lost.length && !agreed.current.has(current.path)) {
          if (pathRef.current === current.path) setDialog({ kind: 'lossy', path: current.path, lost, then });
          else say(t("{name} wasn't saved", { name: current.name }), 'danger');
          return false;
        }
        const edits = savedEdits();
        const bytes = await encode(o.el, edits, lossless ? 'png' : toExt);
        const saved = newVersion(to, await api.saveImage(to, bytes, from, 'all', lost.length > 0));
        changes.current++;
        // The next Ctrl+Z is meant for what was just saved, not for an older turn or delete of another picture.
        lastUndo.current = null;
        const here = pathRef.current === current.path;
        const all = here && JSON.stringify(savedRef.current()) === JSON.stringify(edits);
        if (over) {
          unseen.current = here && !all ? { path: current.path, modified: saved.modified } : null;
          setAllFiles((fs) => fs.map((f) => (f.path === current.path ? { ...f, modified: here && !all ? f.modified : saved.modified, size: saved.size, stamp: saved.stamp } : f)));
          if (all) resetEdits();
          say(t('Saved {name}', { name: current.name }), 'success', 'check');
        } else {
          if (all) {
            resetEdits();
            setVisualTurns(null);
            if (dirKey(dirName(to)) === dirKey(folder)) await openPath(to);
          }
          say(t('Saved {name}', { name: baseName(to) }), 'success', 'check');
        }
        return all;
      } catch (e) {
        say(errText(e), 'danger');
        return false;
      }
    };
    setSaving(true);
    saveRun.current = run();
    return saveRun.current.finally(() => { saveRun.current = null; setSaving(false); });
  }, [current, edits, cropMode, cropRect, folder, openPath, resetEdits, say]); // eslint-disable-line react-hooks/exhaustive-deps

  const saveAs = useCallback(async () => {
    if (!current) return false;
    const e = ext(current.path);
    const pasted = isPasted(current.path);
    const stem = (pasted && paths.pictures ? `${paths.pictures}\\${baseName(current.path)}` : current.path).replace(/\.[^.\\/]+$/, '');
    // Photos Gazou can't write back (HEIC, RAW, AVIF) become JPEGs; the rest PNG.
    const def = pasted ? `${stem}.png` : saveableExt(e) ? `${stem}-edited.${e}` : `${stem}-edited.${canEdit(current.path) ? 'jpg' : 'png'}`;
    let to: string | null;
    try {
      to = await saveDialog({ defaultPath: def, filters: [
        { name: 'JPEG', extensions: ['jpg', 'jpeg'] }, { name: 'PNG', extensions: ['png'] }, { name: 'WebP', extensions: ['webp'] },
        { name: 'BMP', extensions: ['bmp'] }, { name: 'TIFF', extensions: ['tif', 'tiff'] }] });
    } catch (err) { say(sentences(t("Nothing was saved: the Save dialog didn't open."), errText(err)), 'danger'); return false; }
    if (!to) return false;
    return doSave(to);
  }, [current, doSave, paths, say]); // eslint-disable-line react-hooks/exhaustive-deps

  /** A picture vanished while it was being edited: offer to save the edited picture as a copy. The offer
   * (and the picture in memory) lasts a minute, or until another message takes its place. */
  const offerCopy = (gone: string, el: HTMLImageElement, e: Edits, why = '') => setToast({
    id: Date.now(), tone: 'danger', ms: 60_000, rescue: true,
    text: why || t("{name} isn't in this folder any more. Your changes to it aren't saved.", { name: baseName(gone) }),
    action: { label: t('Save a copy'), run: () => { void saveCopy(gone, el, e); } },
  });
  const saveCopy = async (gone: string, el: HTMLImageElement, e: Edits) => {
    const x = ext(gone);
    let to: string | null;
    try {
      to = await saveDialog({ defaultPath: `${gone.replace(/\.[^.\\/]+$/, '')}-edited.${saveableExt(x) ? x : 'jpg'}`, filters: [
        { name: 'JPEG', extensions: ['jpg', 'jpeg'] }, { name: 'PNG', extensions: ['png'] }, { name: 'WebP', extensions: ['webp'] },
        { name: 'BMP', extensions: ['bmp'] }, { name: 'TIFF', extensions: ['tif', 'tiff'] }] });
    } catch (err) { offerCopy(gone, el, e, sentences(t("Nothing was saved: the Save dialog didn't open."), sentence(errText(err)), t('Your changes to {name} are still kept for a minute.', { name: baseName(gone) }))); return; }
    if (!to) { offerCopy(gone, el, e); return; }
    const toExt = ext(to);
    if (!saveableExt(toExt)) { offerCopy(gone, el, e, t("Can't save as .{ext}. Choose JPEG, PNG, WebP, BMP or TIFF.", { ext: toExt })); return; }
    try {
      // No source: the file it came from is gone, and another one by that name may be in its place.
      await api.saveImage(to, await encode(el, e, toExt));
      say(t('Saved {name}', { name: baseName(to) }), 'success', 'check');
    } catch (err) {
      offerCopy(gone, el, e, sentences(sentence(errText(err)), t('Your changes to {name} are still kept for a minute.', { name: baseName(gone) })));
    }
  };

  const save = useCallback(() => {
    if (!current || !edited) return;
    // A pasted image lives in a working folder: ask where it should go.
    if (!saveableExt(ext(current.path)) || isPasted(current.path)) saveAs(); else doSave();
  }, [current, edited, doSave, saveAs]); // eslint-disable-line react-hooks/exhaustive-deps

  const exportCopy = async (to: string, bytes: Uint8Array, keep: Keep) => {
    if (!current) return false;
    try {
      await api.saveImage(to, bytes, current, keep);
      setToast({ id: Date.now(), text: t('Exported {name} ({size})', { name: baseName(to), size: formatBytes(bytes.length) }), tone: 'success', icon: 'check',
        action: { label: t('Show||button: shows the saved file in its folder'), run: () => api.showInFolder(to) } });
      if (dirKey(dirName(to)) === dirKey(folder)) refreshList();
      return true;
    } catch (e) { say(errText(e), 'danger'); return false; }
  };
  const startExport = () => {
    if (!current || !showingRef.current || !original.current) return;
    if (compare) return;
    setDialog({ kind: 'export' });
  };

  /* ---------- delete ---------- */
  const removeFromList = useCallback((p: string) => {
    changes.current++;
    setAllFiles((fs) => fs.filter((f) => f.path !== p));
    // By now another picture may be on screen, with edits of its own.
    const { files, curPath } = shownRef.current;
    if (p !== curPath) return;
    const i = files.findIndex((f) => f.path === p);
    const next = files[i + 1] ?? files[i - 1];
    setCurPath(next?.path ?? '');
    resetEdits(); setZoom(null);
  }, [resetEdits]);

  /** Forgets a file's pick and stars (another file may get its name later), and returns them. */
  const dropRating = (p: string): Promise<Rating> => {
    const key = baseName(p).toLowerCase();
    const shown = ratings[key] ?? NO_RATING;
    setRatings((rs) => { if (!rs[key]) return rs; const n = { ...rs }; delete n[key]; return n; });
    const marked = !!(shown.flag || shown.stars);
    const taken = changeMarks(() => api.takeRating(p), marked);
    taken.then(() => marksKnown(p, NO_RATING), (e) => { if (marked) say(errText(e), 'danger'); });
    return taken.catch(() => shown);
  };
  const restore = async (p: string, before: Promise<Rating>) => {
    // Someone may have brought it back by hand. Then it gets its pick and stars all the same.
    const failed = await api.restoreFromTrash(p).then(() => null, (e) => ({ e }));
    const r = await before;
    if ((r.flag || r.stars) && (!failed || await api.fileInfo(p).then(() => true, () => false))) {
      await changeMarks(() => api.changeRating(p, r)).catch((e) => say(errText(e), 'danger'));
    }
    if (failed) throw failed.e;
  };
  const del = async (p: string, done = t('Moved to Recycle Bin')) => {
    await flushRotation.current();
    try {
      await api.deleteToTrash(p);
      const before = dropRating(p);
      removeFromList(p);
      say(done, 'neutral', 'trash', async () => {
        try { await restore(p, before); guardRef.current(() => openPath(p)); } catch (e) { say(errText(e), 'danger'); }
      });
    } catch (e) {
      if (e === 'no-bin') setDialog({ kind: 'delete', path: p, noBin: true });
      else say(sentences(t("Can't delete {name}.", { name: baseName(p) }), errText(e)), 'danger');
    }
  };

  const askDelete = () => { if (!current) return; if (prefs.confirmDelete) setDialog({ kind: 'trash', path: current.path }); else del(current.path); };

  const delPermanently = async (p: string) => {
    await flushRotation.current();
    try { await api.deletePermanently(p); dropRating(p); removeFromList(p); say(t('Deleted {name}', { name: baseName(p) }), 'neutral', 'trash'); }
    catch (e) { say(errText(e), 'danger'); }
  };

  /** Moves every rejected image to the Recycle Bin, with one Undo for all of them. */
  const deleteRejects = async (list: string[]) => {
    await flushRotation.current();
    const gone: Array<[string, Promise<Rating>]> = [];
    for (const p of list) {
      try { await api.deleteToTrash(p); gone.push([p, dropRating(p)]); } catch (e) {
        if (e === 'no-bin') { say(t('This drive has no Recycle Bin, so the rejected images are still there.'), 'danger'); break; }
        // In use or missing: left alone.
      }
    }
    if (!gone.length) return;
    changes.current++;
    const left = new Set(gone.map(([p]) => p));
    setAllFiles((fs) => fs.filter((f) => !left.has(f.path)));
    // Edits of a picture that stays, stay too.
    if (left.has(shownRef.current.curPath)) {
      const stay = files.find((f) => !left.has(f.path));
      if (stay) setCurPath(stay.path);
      resetEdits();
    }
    setFilter('all');
    const failed = list.length - gone.length;
    say(failed ? tn(gone.length, "Moved {n} rejected image to the Recycle Bin ({failed} couldn't be moved)", "Moved {n} rejected images to the Recycle Bin ({failed} couldn't be moved)", { failed })
      : tn(gone.length, 'Moved {n} rejected image to the Recycle Bin', 'Moved {n} rejected images to the Recycle Bin'), 'neutral', 'trash', async () => {
      for (const [p, before] of gone) { try { await restore(p, before); } catch { /* already restored */ } }
      changes.current++;
      refreshList();
      readMarks();
    });
  };

  /* ---------- picks, rejects, stars ---------- */
  const rate = (change: Partial<Rating>, advance = false) => {
    if (!current) return;
    const { path: p, name } = current, key = name.toLowerCase();
    const r = { ...ratingOf(current), ...change } as Rating;
    const mark = () => {
      setRatings((rs) => {
        const n = { ...rs };
        if (!r.flag && !r.stars) delete n[key]; else n[key] = r;
        return n;
      });
      changeMarks(() => api.changeRating(p, change)).then((now) => marksKnown(p, now), (e) => say(errText(e), 'danger'));
    };
    if (!matches(filter, r)) {
      // It leaves the list with this, so unsaved edits are asked about first.
      const next = files[index + 1] ?? files[index - 1];
      guard(() => { mark(); if (next) moveTo(next.path); });
      return;
    }
    mark();
    const next = files[index + 1];
    if (next && advance && prefs.advanceOnFlag && !slideshow && !compare) guard(() => moveTo(next.path));
  };
  /** Where Pick or Reject moves an image: the chosen folder, or "Picks" / "Rejects" next to the image. */
  const flagFolder = (f: Entry, flag: 1 | 2) => (flag === 1 ? prefs.pickFolder : prefs.rejectFolder) || inDir(dirName(f.path), flag === 1 ? 'Picks' : 'Rejects');
  /** Pick or Reject that moves the image into a folder, keeping its rating there. Undo moves it back. */
  const flagAndMove = async (f: Entry, flag: 1 | 2) => {
    await flushRotation.current();
    const dest = flagFolder(f, flag);
    try {
      const to = await api.moveToFolder(f.path, dest);
      if (to === f.path) { rate({ flag }, true); return; }
      const saved = changeMarks(() => api.moveRating(f.path, to, flag));
      setRatings((rs) => { const n = { ...rs }; delete n[f.name.toLowerCase()]; return n; });
      removeFromList(f.path);
      say(flag === 1 ? t('Picked, moved to {folder}', { folder: baseName(dest) }) : t('Rejected, moved to {folder}', { folder: baseName(dest) }), 'neutral', flag === 1 ? 'pick' : 'reject', async () => {
        try {
          const back = await api.moveToFolder(to, dirName(f.path));
          await saved.then((before) => changeMarks(() => api.moveRating(to, back, before.flag))).catch((e) => say(errText(e), 'danger'));
          guardRef.current(() => openPath(back));
        } catch (e) { say(errText(e), 'danger'); }
      });
      saved.catch((e) => say(errText(e), 'danger'));
    } catch (e) { say(errText(e), 'danger'); }
  };
  const toggleFlag = (flag: 1 | 2) => {
    if (!current) return;
    const was = ratingOf(current).flag;
    if (was !== flag && !compare && !slideshow) {
      const action = flag === 1 ? prefs.pickAction : prefs.rejectAction;
      // Already in the default "Picks" / "Rejects" folder: just mark it.
      const inPlace = !(flag === 1 ? prefs.pickFolder : prefs.rejectFolder) && baseName(dirName(current.path)).toLowerCase() === (flag === 1 ? 'picks' : 'rejects');
      if (action === 'recycle' && flag === 2) { guard(() => del(current.path, t('Rejected, moved to the Recycle Bin'))); return; }
      if (action === 'move' && !inPlace) { guard(() => flagAndMove(current, flag)); return; }
    }
    rate({ flag: was === flag ? 0 : flag }, was !== flag);
  };
  const setStars = (n: number) => rate({ stars: ratingOf(current).stars === n ? 0 : n });

  const culling = prefs.culling;
  // Pick and reject turned off: show everything again.
  useEffect(() => { if (!culling && filter !== 'all') setFilter('all'); }, [culling]); // eslint-disable-line react-hooks/exhaustive-deps
  const cullingOff = () => setToast({ id: Date.now(), text: t('Pick and reject is off.'), tone: 'neutral', icon: 'pick',
    action: { label: t('Turn on'), run: () => setPrefs((p) => ({ ...p, culling: true })) } });

  const chooseFilter = (f: Filter) => {
    if (f !== 'all' && !allFiles.some((x) => matches(f, ratings[x.name.toLowerCase()]))) {
      say(t('No images here match "{filter}" yet.', { filter: t(FILTERS.find(([v]) => v === f)![1]) }), 'neutral', 'info');
      return;
    }
    guard(() => {
      setFilter(f);
      const list = allFiles.filter((x) => matches(f, ratings[x.name.toLowerCase()]));
      if (!list.some((x) => x.path === curPath)) moveTo(list[0].path);
    });
  };
  // The last image matching the filter was unmarked: show everything again.
  useEffect(() => {
    if (filter !== 'all' && allFiles.length && !files.length) {
      setFilter('all');
      // An offer to save a vanished picture's edits stays: it says this too.
      setToast((now) => now?.rescue ? { ...now, text: sentences(now.text, t('All images are shown again.')) }
        : { id: Date.now(), text: t('Nothing left to show with that filter, so all images are shown.'), tone: 'neutral', icon: 'info' });
    }
  }, [filter, allFiles.length, files.length, say]);

  /* ---------- compare ---------- */
  const pinned = compare ? allFiles.find((f) => f.path === compare.pinned) : undefined;
  useEffect(() => { if (compare && !pinned) setCompare(null); }, [compare, pinned]);
  const startCompare = () => {
    if (!current || files.length < 2) return;
    guard(() => {
      const next = files[index + 1] ?? files[index - 1];
      setCompare({ pinned: current.path });
      setPanel(null); setPicker(false);
      moveTo(next.path);
    });
  };

  /* ---------- copy, paste, wallpaper, drag out ---------- */
  const copyImage = useCallback(async () => {
    if (!current || !showingRef.current) return;
    try {
      const o = original.current;
      // What you see: edits and markup included. AVIF and SVG only the page can draw.
      if (o && (edited || ['avif', 'svg'].includes(ext(current.path)))) {
        await api.copyPng(await encode(o.el, savedEdits(), 'png'));
        say(edited ? t('Copied the edited image') : t('Copied image'), 'success', 'check');
      } else {
        await api.copyImage(current.path); say(t('Copied image'), 'success', 'check');
      }
    } catch (e) { say(errText(e), 'danger'); }
  }, [current, edited, edits, cropMode, cropRect, say]); // eslint-disable-line react-hooks/exhaustive-deps
  const copyPath = useCallback(async () => {
    if (!current) return;
    await api.copyText(current.path); say(t('Copied file path'), 'success', 'check');
  }, [current, say]);
  const paste = useCallback(async () => {
    try {
      const p = await api.pasteClipboard();
      if (p) guard(() => openPath(p));
      else say(t('Nothing to paste. Copy an image, or an image file in File Explorer, first.'), 'neutral', 'info');
    } catch (e) { say(errText(e), 'danger'); }
  }, [guard, openPath, say]);
  const setWallpaper = useCallback(async () => {
    if (!current || !showingRef.current) return;
    try {
      const o = original.current;
      // Windows may not read these itself.
      if (o && ['avif', 'svg', 'webp'].includes(ext(current.path))) await api.setWallpaperPng(await encode(o.el, NO_EDITS, 'png'));
      else await api.setWallpaper(current.path);
      say(t('Set as desktop background'), 'success', 'check');
    } catch (e) { say(errText(e), 'danger'); }
  }, [current, say]);
  const dragOut = useCallback((p: string) => {
    draggingOut.current = true;
    api.dragOut(p).catch((e) => say(errText(e), 'danger')).finally(() => { window.setTimeout(() => { draggingOut.current = false; setDragOver(false); }, 300); });
  }, [say]);
  const pickColour = useCallback(async (hex: string) => {
    await api.copyText(hex);
    say(`Copied ${hex}`, 'success', 'check');
  }, [say]);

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
    moveTo(files[(index + d + n) % n].path);
  };
  const slideHeld = !slideshow || slideshow.paused || !!dialog || tellDamaged || !!menu;
  useEffect(() => {
    if (slideHeld || files.length < 2) return;
    const t = window.setInterval(() => slideStep.current(1), prefs.slideshowSeconds * 1000);
    return () => clearInterval(t);
  }, [slideHeld, files.length, prefs.slideshowSeconds]);
  // The screen stays on while it plays.
  const playing = !!slideshow && !slideshow.paused;
  useEffect(() => {
    if (!playing) return;
    const lock = navigator.wakeLock?.request('screen').catch(() => null);
    return () => { lock?.then((l) => l?.release()).catch(() => {}); };
  }, [playing]);
  const wasFullscreen = useRef(false);
  const startSlideshow = () => { if (!files.length) return; guard(() => { wasFullscreen.current = fullscreen; resetEdits(); setCompare(null); setPicker(false); setSlideshow({ paused: false }); toggleFullscreen(true); }); };
  const stopSlideshow = () => { setSlideshow(null); toggleFullscreen(wasFullscreen.current); };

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
  const editable = !!current && canEdit(current.path);
  const rejects = allFiles.filter((f) => ratings[f.name.toLowerCase()]?.flag === 2);
  const viewItems = (): MenuItem[] => {
    const count = (f: Filter) => allFiles.filter((x) => matches(f, ratings[x.name.toLowerCase()])).length;
    return [
      ...(culling ? [
        { header: t('Show||above the list of which images are shown: all, picks, rejects') },
        ...FILTERS.map(([f, label]): MenuItem => ({ icon: 'blank', label: `${t(label)} (${num(count(f))})`, checked: filter === f, run: () => chooseFilter(f) })),
        '-',
      ] as MenuItem[] : []),
      { header: t('Sort by') },
      ...SORTS.map(([by, label]): MenuItem => ({ icon: 'blank', label: t(label), checked: prefs.sortBy === by, run: () => setPrefs({ ...prefs, sortBy: by }) })),
      { icon: 'blank', label: t('Reverse order'), checked: prefs.sortDesc, disabled: prefs.sortBy === 'windows', run: () => setPrefs({ ...prefs, sortDesc: !prefs.sortDesc }) },
      '-',
      { icon: 'pick', label: t('Pick and reject'), checked: culling, run: () => setPrefs({ ...prefs, culling: !culling }) },
      ...(culling ? [{ icon: 'trash', label: t('Move rejects to Recycle Bin… ({n})', { n: num(rejects.length) }), danger: true, disabled: !rejects.length, run: () => {
        const ask = () => setDialog({ kind: 'rejects', paths: rejects.map((f) => f.path) });
        if (r.flag === 2) guard(ask); else ask();
      } }] as MenuItem[] : []),
    ];
  };
  const moreItems = (): MenuItem[] => [
    { icon: 'folder-open', label: t('Open…'), shortcut: 'Ctrl+O', run: () => guard(pickFile) },
    { icon: 'paste', label: t('Paste image'), shortcut: 'Ctrl+V', run: paste },
    { icon: 'save', label: t('Save as…'), shortcut: 'Ctrl+Shift+S', run: saveAs, disabled: !current || !original.current },
    { icon: 'export', label: t('Export a copy…'), shortcut: 'Ctrl+E', run: startExport, disabled: !showing || !!compare },
    '-',
    { icon: 'copy', label: edited ? t('Copy edited image') : t('Copy image'), shortcut: 'Ctrl+C', run: copyImage, disabled: !showing },
    { icon: 'link', label: t('Copy file path'), shortcut: 'Ctrl+Shift+C', run: copyPath, disabled: !current },
    { icon: 'folder', label: t('Show in folder'), run: () => current && api.showInFolder(current.path), disabled: !current },
    { icon: 'open-with', label: t('Open with…'), run: () => current && api.openWith(current.path), disabled: !current },
    { icon: 'wallpaper', label: t('Set as desktop background'), run: setWallpaper, disabled: !showing },
    '-',
    { icon: 'compare', label: compare ? t('Stop comparing') : t('Compare side by side'), shortcut: 'S', run: () => (compare ? setCompare(null) : startCompare()), disabled: files.length < 2 },
    { icon: 'eyedropper', label: t('Colour picker'), shortcut: 'K', run: () => setPicker((v) => !v), disabled: !showing || !!compare },
    { icon: 'play', label: t('Slideshow'), shortcut: 'F5', run: startSlideshow, disabled: files.length < 2 },
    { icon: 'film', label: film ? t('Hide filmstrip') : t('Show filmstrip'), shortcut: 'T', run: () => setFilm((f) => !f) },
    { icon: 'pin', label: t('Keep on top'), shortcut: 'Ctrl+T', checked: onTop, run: () => setOnTop((v) => !v) },
    { icon: 'brightness', label: isLightTheme(shownTheme) ? t('Dark theme') : t('Light theme'), run: () => setTheme(isLightTheme(shownTheme) ? 'dark' : 'light') },
    { icon: 'settings', label: t('Settings'), shortcut: 'Ctrl+,', run: () => setDialog({ kind: 'settings' }) },
    { icon: 'keyboard', label: t('Keyboard shortcuts'), shortcut: '?', run: () => setDialog({ kind: 'shortcuts' }) },
    { icon: 'download', label: t('Check for updates…'), run: () => setDialog({ kind: 'updates' }) },
  ];
  const r = ratingOf(current);
  const contextItems = (): MenuItem[] => [
    { icon: 'copy', label: edited ? t('Copy edited image') : t('Copy image'), shortcut: 'Ctrl+C', run: copyImage, disabled: !showing },
    { icon: 'link', label: t('Copy file path'), shortcut: 'Ctrl+Shift+C', run: copyPath },
    { icon: 'folder', label: t('Show in folder'), run: () => current && api.showInFolder(current.path) },
    { icon: 'open-with', label: t('Open with…'), run: () => current && api.openWith(current.path) },
    ...(culling ? ['-',
      { icon: 'pick', label: r.flag === 1 ? t('Unpick') : t('Pick'), shortcut: 'P', run: () => toggleFlag(1) },
      { icon: 'reject', label: r.flag === 2 ? t('Unreject') : t('Reject'), shortcut: 'X', run: () => toggleFlag(2) },
    ] as MenuItem[] : []),
    '-',
    { icon: 'rotate-right', label: t('Rotate right'), shortcut: 'R', run: () => rotate(1), disabled: !showing || !!compare },
    { icon: 'rotate-left', label: t('Rotate left'), shortcut: 'Shift+R', run: () => rotate(-1), disabled: !showing || !!compare },
    { icon: 'crop', label: t('Crop'), shortcut: 'C', run: startCrop, disabled: !showing || !editable || !!compare },
    { icon: 'markup', label: t('Markup'), shortcut: 'M', run: startMarkup, disabled: !showing || !editable || !!compare },
    { icon: 'export', label: t('Export a copy…'), shortcut: 'Ctrl+E', run: startExport, disabled: !showing || !!compare },
    { icon: 'wallpaper', label: t('Set as desktop background'), run: setWallpaper, disabled: !showing },
    '-',
    { icon: 'info', label: t('Info'), shortcut: 'I', run: () => setPanel('info') },
    { icon: 'trash', label: t('Delete'), shortcut: 'Delete', danger: true, run: askDelete },
  ];

  /* ---------- keyboard: one handler, capture phase, so ← → always work ---------- */
  const keyRef = useRef<(e: KeyboardEvent) => void>(() => {});
  keyRef.current = (e: KeyboardEvent) => {
    const tag = (e.target as HTMLElement)?.tagName;
    if ((tag === 'INPUT' && ['text', 'number'].includes((e.target as HTMLInputElement).type)) || tag === 'SELECT') return;
    const ctrl = e.ctrlKey || e.metaKey, shift = e.shiftKey, k = e.key, lk = k.toLowerCase();
    // Stars by key position, so Ctrl+1 works on any keyboard layout.
    const digit = /^Digit([0-5])$/.exec(e.code)?.[1];
    let used = true;
    if (dialog) {
      if (k === 'Escape') setDialog(null); else used = false;
    } else if (tellDamaged) {
      if (k === 'Escape') { damaged.forEach((d) => damagedLater.current.add(damagedKey(d))); setDamaged([]); } else used = false;
    } else if (menu) {
      if (k === 'Escape') setMenu(null); else used = false;
    } else if (cropMode && (k === 'Enter' || k === 'Escape')) {
      if (k === 'Enter') applyCrop(); else { setCropMode(false); setZoom(null); }
    } else if (markTool && (k === 'Enter' || k === 'Escape')) setMarkTool(null);
    else if (picker && k === 'Escape') setPicker(false);
    else if (compare && k === 'Escape') setCompare(null);
    else if (ctrl && lk === 'o') guard(pickFile);
    else if (ctrl && k === ',') setDialog({ kind: 'settings' });
    else if (ctrl && lk === 'v') paste();
    else if (ctrl && lk === 't') setOnTop((v) => !v);
    else if (!current) {
      if (ctrl && lk === 'z' && lastUndo.current) { lastUndo.current(); setToast(null); }
      else if (!ctrl && (lk === 'f' || k === 'F11')) toggleFullscreen();
      else if (k === 'Escape' && fullscreen) toggleFullscreen(false);
      else if (k === '?') setDialog({ kind: 'shortcuts' });
      else used = false;
    } else if (ctrl && shift && lk === 's') saveAs();
    else if (ctrl && lk === 's') save();
    else if (ctrl && lk === 'e') startExport();
    else if (ctrl && shift && lk === 'c') copyPath();
    else if (ctrl && lk === 'c') copyImage();
    else if (ctrl && lk === 'z') {
      if (!undo() && lastUndo.current) { lastUndo.current(); setToast(null); }
    } else if (ctrl && lk === 'y') {
      step(history.current.redo, history.current.undo);
    } else if (ctrl && digit != null) { if (culling) setStars(Number(digit)); else cullingOff(); }
    else if (ctrl) used = false;
    // Held down: one after the other, as they appear. The ones passed by would only be in the way of the last.
    else if (e.repeat && !settled && !compare && ['ArrowRight', 'ArrowLeft', 'PageDown', 'PageUp'].includes(k)) { /* wait */ }
    else if (k === 'ArrowRight' || k === 'PageDown') { if (slideshow) slideStep.current(1); else goTo(index + 1); }
    else if (k === 'ArrowLeft' || k === 'PageUp') { if (slideshow) slideStep.current(-1); else goTo(index - 1); }
    else if (['p', 'x', 'u'].includes(lk) && !shift && !culling) cullingOff();
    else if (lk === 'p' && !shift) toggleFlag(1);
    else if (lk === 'x' && !shift) toggleFlag(2);
    else if (lk === 'u' && !shift) rate({ flag: 0 });
    else if ((slideshow || compare) && ['r', 'h', 'v', 'c', 'e', 'm', 'k'].includes(lk)) { /* no editing while comparing or in a slideshow */ }
    else if (k === 'Home') goTo(0);
    else if (k === 'End') goTo(files.length - 1);
    else if (k === '+' || k === '=') zoomBy(ZOOM_STEP);
    else if (k === '-' || k === '_') zoomBy(1 / ZOOM_STEP);
    else if (k === '0') setZoom(null);
    else if (k === '1') setZoom(1);
    else if (lk === 'r') rotate(shift ? -1 : 1);
    else if (lk === 'h') flip('h');
    else if (lk === 'v') flip('v');
    else if (lk === 'e') { if (showing) setPanel((p) => (p === 'edit' ? null : 'edit')); }
    else if (lk === 'i') setPanel((p) => (p === 'info' ? null : 'info'));
    else if (lk === 'c') startCrop();
    else if (lk === 'm') { if (markTool) setMarkTool(null); else startMarkup(); }
    else if (lk === 'k') { if (showing) { setMarkTool(null); setPicker((v) => !v); } }
    else if (lk === 's') { if (compare) setCompare(null); else startCompare(); }
    else if (lk === 't') setFilm((f) => !f);
    else if (lk === 'f' || k === 'F11') toggleFullscreen();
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

  // Closing the window with unsaved edits asks first. Listened to once: while a new listener replaced
  // the old one (on every picture), a close asked for in between was lost and the window stayed open.
  const closePath = useRef(path);
  closePath.current = path;
  useEffect(() => {
    const w = getCurrentWindow();
    const un = w.onCloseRequested(async (e) => {
      if (!unsavedRef.current && !rotateTimer.current && !writes.current.running && !marksQueue.current.waiting) return;
      e.preventDefault();
      await flushRotation.current();
      if (!(await marksSavedRef.current(t('Close Gazou once more to leave all the same.')))) return;
      if (!unsavedRef.current) { w.destroy(); return; }
      setDialog({ kind: 'unsaved', path: closePath.current, then: () => { unsavedRef.current = false; w.destroy(); } });
    });
    return () => { un.then((f) => f()); };
  }, []);

  // A codec Windows is missing: offer the Microsoft Store pages.
  useEffect(() => {
    if (!viewError || !current) return;
    const heic = /HEIC/.test(viewError), raw = /Raw Image Extension/.test(viewError);
    if (!heic && !raw) return;
    setToast({ id: Date.now(), text: heic ? t('HEIC needs two free extensions from the Microsoft Store.') : t('Windows can open this RAW file with a free extension.'), tone: 'neutral', icon: 'download',
      action: { label: t('Get it'), run: () => { if (heic) { api.openStore('hevc'); api.openStore('heif'); } else api.openStore('raw'); } } });
  }, [viewError]); // eslint-disable-line react-hooks/exhaustive-deps

  /** Marks a divider that wrapped to the start or end of a row of the top bar, so it can be hidden there.
   * Hidden, not removed: its room stays, so the rows don't wrap differently because of it. */
  const rowEdges = useRef<() => void>();
  const watchRowEdges = useCallback((top: HTMLDivElement | null) => {
    rowEdges.current?.();
    rowEdges.current = undefined;
    if (!top) return;
    const mark = () => {
      const mid = (el: Element) => { const r = el.getBoundingClientRect(); return r.top + r.height / 2; };
      for (const d of top.querySelectorAll('.gz-divider')) {
        const y = mid(d), apart = (el: Element | null) => !el || Math.abs(mid(el) - y) > 8;
        d.classList.toggle('app-row-edge', apart(d.previousElementSibling) || apart(d.nextElementSibling));
      }
    };
    const sizes = new ResizeObserver(mark), parts = new MutationObserver(mark);
    sizes.observe(top);
    if (top.firstElementChild) sizes.observe(top.firstElementChild);
    parts.observe(top, { childList: true, subtree: true });
    mark();
    rowEdges.current = () => { sizes.disconnect(); parts.disconnect(); };
  }, []);

  /* ---------- render ---------- */
  const transparent = ['png', 'webp', 'gif', 'svg', 'ico', 'avif'].includes(ext(path));
  const chromeHidden = fullscreen && idle;
  const turnsShown = visualTurns && visualTurns.path === path ? visualTurns.turns - visualTurns.drawn : 0;
  const setAdj = (key: keyof Adjust) => (v: number) => applyEdit((e) => ({ ...e, adj: { ...e.adj, [key]: v } }), 'adj-' + key);

  const toolbar = current && (
    // When the bar scrolls sideways (a narrow window with a side panel), a tool reached with Tab is shown whole.
    <div ref={watchRowEdges} className={'app-topbar' + (chromeHidden ? ' app-hidden' : '')} onFocus={(e) => e.target.scrollIntoView({ block: 'nearest', inline: 'nearest' })}
      onScrollCapture={(e) => { const bar = e.target as HTMLElement; bar.style.setProperty('--bar-scroll', `${bar.scrollLeft}px`); }}>
      <Toolbar>
        <FileTitle name={current.name} index={index + 1} total={files.length} />
        {culling && filter !== 'all' && <span className="app-filter-chip" title={t('Only some images are shown')}>{t(FILTERS.find(([f]) => f === filter)![1])}</span>}
        {culling && <div className="app-rating" role="group" aria-label={t('Rating||pick, reject and stars')}>
          <IconButton icon="pick" label={r.flag === 1 ? t('Picked') : t('Pick')} shortcut="P" active={r.flag === 1} className="app-rate-pick" onClick={() => toggleFlag(1)} />
          <IconButton icon="reject" label={r.flag === 2 ? t('Rejected') : t('Reject')} shortcut="X" active={r.flag === 2} className="app-rate-reject" onClick={() => toggleFlag(2)} />
          <span className="app-stars">
            {[1, 2, 3, 4, 5].map((n) => (
              <button key={n} type="button" className={'app-star' + (n <= r.stars ? ' is-on' : '')} aria-label={tn(n, '{n} star', '{n} stars')} title={`${tn(n, '{n} star', '{n} stars')} (${keyName('Ctrl')}+${n})`}
                onClick={() => setStars(n)}><Icon name={n <= r.stars ? 'star-filled' : 'star'} /></button>
            ))}
          </span>
        </div>}
        {culling && <ToolbarDivider />}
        <IconButton icon="rotate-left" label={t('Rotate left')} shortcut="Shift+R" onClick={() => rotate(-1)} disabled={!showing || !!compare} />
        <IconButton icon="rotate-right" label={t('Rotate right')} shortcut="R" onClick={() => rotate(1)} disabled={!showing || !!compare} />
        <IconButton icon="crop" label={t('Crop')} shortcut="C" active={cropMode} onClick={() => (cropMode ? applyCrop() : startCrop())} disabled={!editable || !showing || !!compare} />
        <IconButton icon="markup" label={t('Markup')} shortcut="M" active={!!markTool} onClick={() => (markTool ? setMarkTool(null) : startMarkup())} disabled={!editable || !showing || !!compare} />
        <IconButton icon="adjust" label={t('Edit')} shortcut="E" active={panel === 'edit'} onClick={() => setPanel((p) => (p === 'edit' ? null : 'edit'))} disabled={!showing || !!compare} />
        <ToolbarDivider />
        <ZoomControl zoom={scale} mode={zoomMode} onZoomIn={() => zoomBy(ZOOM_STEP)} onZoomOut={() => zoomBy(1 / ZOOM_STEP)} onFit={() => setZoom(null)} onActual={() => setZoom(1)} />
        <ToolbarDivider />
        <IconButton icon="compare" label={t('Compare side by side')} shortcut="S" active={!!compare} onClick={() => (compare ? setCompare(null) : startCompare())} disabled={files.length < 2} />
        <IconButton icon="filter" label={t('Sort and filter')} active={filter !== 'all'} onClick={(e) => {
          const rc = (e.currentTarget as HTMLElement).getBoundingClientRect();
          setMenu({ x: Math.max(8, Math.min(rc.left, window.innerWidth - 300)), y: rc.bottom + 8, items: viewItems() });
        }} />
        <IconButton icon="info" label={t('Info')} shortcut="I" active={panel === 'info'} onClick={() => setPanel((p) => (p === 'info' ? null : 'info'))} />
        <IconButton icon="trash" label={t('Delete')} shortcut="Delete" onClick={askDelete} />
        <IconButton icon="fullscreen" label={fullscreen ? t('Exit fullscreen') : t('Fullscreen')} shortcut="F11" onClick={() => toggleFullscreen()} />
        <IconButton icon="more" label={t('More')} onClick={(e) => {
          const rc = (e.currentTarget as HTMLElement).getBoundingClientRect();
          setMenu({ x: Math.max(8, rc.right - 260), y: rc.bottom + 8, items: moreItems() });
        }} />
      </Toolbar>
    </div>
  );

  const editPanel = panel === 'edit' && current && !compare && (
    <Panel title={t('Edit')} onClose={() => setPanel(null)} footer={editable ? (
      <>
        <Button variant="ghost" icon="undo" disabled={!dirty && !cropMode} onClick={resetEdits}>{t('Revert')}</Button>
        <span className="gz-spacer" />
        <Button onClick={saveAs} disabled={saving}>{t('Save as…')}</Button>
        <Button variant="primary" pending={dirty} disabled={!edited || saving} onClick={save}>{saving ? t('Saving…') : t('Save')}</Button>
      </>
    ) : undefined}>
      {!editable ? (
        <p className="gz-caption">{t('{type} files can be viewed but not edited. Rotation still works on screen.', { type: ext(path).toUpperCase() })}</p>
      ) : (
        <>
          <PanelSection title={t('Rotate and flip')}>
            <div className="gz-section-row">
              <IconButton icon="rotate-left" label={t('Rotate left')} shortcut="Shift+R" onClick={() => rotate(-1)} disabled={!showing} />
              <IconButton icon="rotate-right" label={t('Rotate right')} shortcut="R" onClick={() => rotate(1)} disabled={!showing} />
              <IconButton icon="flip-horizontal" label={t('Flip horizontal')} shortcut="H" active={edits.flipH} onClick={() => flip('h')} />
              <IconButton icon="flip-vertical" label={t('Flip vertical')} shortcut="V" active={edits.flipV} onClick={() => flip('v')} />
            </div>
            <p className="gz-caption">{dirty || !canRotateOnDisk(path) || !prefs.autoSaveRotation ? t('Rotation joins your other edits until you save.') : t('Rotation is saved straight away.')}</p>
          </PanelSection>
          <PanelSection title={t('Crop')} action={cropMode ? <Button variant="ghost" onClick={applyCrop}>{t('Done')} <Kbd keys="Enter" /></Button>
            : <Button variant="ghost" icon="crop" onClick={startCrop}>{edits.crop ? t('Adjust crop') : t('Crop')}</Button>}>
            {cropMode && (
              <SegmentedControl<Ratio> label={t('Crop ratio')} fullWidth value={cropRatio} onChange={setRatio} options={[
                { value: 'free', label: t('Free||crop to any shape') }, { value: 'original', label: t('Orig.||short for Original: crop to the shape the picture has. At most 7 letters') }, { value: '1:1', label: '1:1' },
                { value: '4:3', label: '4:3' }, { value: '16:9', label: '16:9' }]} />
            )}
          </PanelSection>
          <PanelSection title={t('Markup')} action={<Button variant="ghost" icon="markup" onClick={() => (markTool ? setMarkTool(null) : startMarkup())}>{markTool ? t('Done') : t('Draw')}</Button>}>
            <p className="gz-caption">{edits.marks.length ? sentences(tn(edits.marks.length, '{n} mark.', '{n} marks.||drawn on the picture'), t('Pen, highlighter, arrows, shapes, text and blur. Press M.')) : t('Pen, highlighter, arrows, shapes, text and blur. Press M.')}</p>
          </PanelSection>
          <PanelSection title={t('Adjust')}>
            <Slider label={t('Brightness')} icon="brightness" value={edits.adj.b} onChange={setAdj('b')} />
            <Slider label={t('Contrast')} icon="contrast" value={edits.adj.c} onChange={setAdj('c')} />
            <Slider label={t('Saturation')} icon="saturation" value={edits.adj.s} onChange={setAdj('s')} />
            <Slider label={t('Warmth')} icon="temperature" value={edits.adj.w} onChange={setAdj('w')} />
            <p className="gz-caption">{t('Double-click a slider to reset it. ↑ ↓ adjust the focused slider.')}</p>
          </PanelSection>
          <PanelSection title={t('Share')}>
            <Button icon="export" onClick={startExport} disabled={!showing}>{t('Export a copy…')} <Kbd keys="Ctrl+E" /></Button>
            <p className="gz-caption">{t('Another format, a smaller size, without the location.')}</p>
          </PanelSection>
        </>
      )}
    </Panel>
  );

  const shown = original.current;
  const infoPanel = panel === 'info' && current && (
    <Panel title={t('Info')} onClose={() => setPanel(null)}>
      <PanelSection title={t('File')}>
        <MetaList rows={([
          [t('Name||of a file'), current.name],
          [t('Dimensions||of a picture, in pixels'), shown ? `${shown.w} × ${shown.h}` : '…'],
          [t('Size||of a file'), formatBytes(info?.size ?? current.size)],
          [t('Type||kind of file'), ext(current.path).toUpperCase()],
          [t('Modified||when the file was last changed'), formatDate(info?.modified ?? current.modified)],
          [t('Rating||pick, reject and stars'), [r.flag === 1 ? t('Pick||the mark an image has') : r.flag === 2 ? t('Reject||the mark an image has') : '', r.stars ? '★'.repeat(r.stars) : ''].filter(Boolean).join(' · ')],
          [t('Folder'), folder],
        ] as Array<[string, string]>).filter(([, v]) => v)} />
      </PanelSection>
      {info && info.exif.length > 0 && (
        <PanelSection title={t('Camera')}><MetaList rows={info.exif.map(([k, v]) => [t(EXIF[k] ?? k), k === 'Taken' ? taken(v) : v])} /></PanelSection>
      )}
      {shown && showing && (
        <PanelSection title={t('Histogram')}><Histogram img={shown.el} /></PanelSection>
      )}
      <PanelSection title={t('Colour')}>
        <Button icon="eyedropper" onClick={() => setPicker((v) => !v)} disabled={!showing}>{picker ? t('Stop picking') : t('Pick a colour')} <Kbd keys="K" /></Button>
      </PanelSection>
    </Panel>
  );

  const geomAspectNow = useMemo(() => geomAspect(), [edits.turns, originalReady]); // eslint-disable-line react-hooks/exhaustive-deps

  // Marks over the image: from original pixels, through the edits, to where the image is drawn.
  const marksOverlay = (rect: { left: number; top: number; width: number; height: number }) => {
    const o = original.current;
    if (!o || !baseSrc || (!markTool && !edits.marks.length)) return null;
    const g = geometryMatrix(o.w, o.h, edits, !cropMode);
    const toScreen = new DOMMatrix().translate(rect.left, rect.top).scale(rect.width / g.w).multiply(g.m);
    return (
      <MarksLayer img={rect} toScreen={toScreen} imgW={o.w} imgH={o.h} src={baseSrc} marks={edits.marks} tool={markTool}
        color={prefs.markColor} step={prefs.markSize} onAdd={addMark} onRemove={removeMark} />
    );
  };

  const hint = picker ? t('Colour picker · click to copy · Esc to stop') : slideshow ? (slideshow.paused ? t('Paused · Space to resume') : t('Slideshow · Esc to stop')) : null;

  const speak = (l: string) => { setLanguage(l); redraw((n) => n + 1); };

  return (
    <div className="gz-window app" onMouseMove={fullscreen ? wake : undefined} onClick={() => menu && setMenu(null)}>
      <div className="gz-window-main">
        <div className="app-stage-col">
          {loading ? (
            <div className="gz-stage">
              {opening && <p className="app-opening" role="status">{t('Opening {name}…', { name: baseName(opening) })}<span>{opening}</span></p>}
            </div>
          ) : !current ? (
            <div className="app-empty-wrap">
              <EmptyState onOpen={pickFile} over={dragOver} recent={recent} onOpenRecent={openPath} />
              <div className="app-empty-foot">
                <Button variant="ghost" icon="paste" onClick={paste}>{t('Paste image')}</Button>
                <Button variant="ghost" icon="settings" onClick={() => setDialog({ kind: 'settings' })}>{t('Settings')}</Button>
                <Button variant="ghost" icon="download" onClick={() => setDialog({ kind: 'updates' })}>{t('Check for updates')}</Button>
              </div>
            </div>
          ) : compare && pinned ? (
            <div className="gz-stage app-stage" onContextMenu={(e) => e.preventDefault()}>
              <Compare left={pinned} right={current} leftRating={culling ? ratingOf(pinned) : NO_RATING} rightRating={culling ? r : NO_RATING} insetTop={chromeHidden ? 0 : 60}
                onSwap={() => { setCompare({ pinned: current.path }); moveTo(pinned.path); }} />
              {toolbar}
            </div>
          ) : (
            <Stage src={stageSrc} name={current.name} error={viewError} zoom={zoom} onZoom={setZoom} turns={turnsShown} adjust={edits.adj}
              transparent={transparent} insetTop={chromeHidden ? 0 : 60} onScale={setScale} onShown={onShown}
              enlarge={prefs.enlargeSmall} wheelNavigates={prefs.wheel === 'navigate' && !markTool}
              onPrev={() => goTo(index - 1)} onNext={() => goTo(index + 1)} atStart={index === 0} atEnd={index === files.length - 1}
              panLocked={cropMode || !!markTool} picker={picker} onPick={pickColour}
              onDragOut={!cropMode && !markTool && !dirty ? () => dragOut(current.path) : undefined}
              onContextMenu={(e) => { e.preventDefault(); if (markTool) return; setMenu({ x: Math.min(e.clientX, window.innerWidth - 270), y: Math.min(e.clientY, window.innerHeight - 560), items: contextItems() }); }}
              overlay={(rect) => (
                <>
                  {marksOverlay(rect)}
                  {cropMode && (
                    <CropOverlay img={rect} rect={cropRect} ratio={ratioValue(cropRatio)} imgAspect={geomAspectNow} onChange={setCropRect}
                      pixels={original.current ? (edits.turns % 2 ? { w: original.current.h, h: original.current.w } : { w: original.current.w, h: original.current.h }) : { w: 0, h: 0 }} />
                  )}
                </>
              )}>
              {toolbar}
              {markTool && (
                <MarkupBar tool={markTool} onTool={chooseTool} color={prefs.markColor} onColor={(c) => setPrefs({ ...prefs, markColor: c })}
                  step={prefs.markSize} onStep={(s) => setPrefs({ ...prefs, markSize: s })} hidden={chromeHidden}
                  canUndo={history.current.undo.length > 0} onUndo={undo} canClear={edits.marks.length > 0}
                  onClear={() => applyEdit((e) => ({ ...e, marks: [] }), 'clear')} onDone={() => setMarkTool(null)} />
              )}
              {hint && <div className={'app-slideshow' + (chromeHidden && !picker ? ' app-hidden' : '')}><Icon name={picker ? 'eyedropper' : slideshow?.paused ? 'pause' : 'play'} />{hint}</div>}
            </Stage>
          )}
          {current && film && !fullscreen && <Filmstrip files={files} index={index} onSelect={goTo} ratings={culling ? ratings : undefined} onDragOut={dragOut} />}
        </div>
        {editPanel || infoPanel}
      </div>

      {toast && (
        <div className="app-toast" key={toast.id} onMouseEnter={() => clearTimeout(toastTimer.current)} onMouseLeave={() => armToast(2000)}>
          <Toast tone={toast.tone} icon={toast.icon} actionLabel={toast.undo ? t('Undo') : toast.action?.label}
            onAction={() => { if (toast.undo) toast.undo(); else toast.action?.run(); setToast(null); }} onClose={() => setToast(null)}>{toast.text}</Toast>
        </div>
      )}
      {menu && <div className="app-menu" ref={(el) => keepInside(el)} style={{ left: menu.x, top: menu.y }} onClick={(e) => e.stopPropagation()}>
        <ContextMenu items={menu.items} onDone={() => setMenu(null)} />
      </div>}
      {tellDamaged && <DamagedDialog files={damaged} onRead={toldDamaged} onError={(e) => say(errText(e), 'danger')} />}

      {dialog?.kind === 'unsaved' && dialog.path === current?.path && (
        <Dialog title={t('Save changes to {name}?', { name: baseName(dialog.path) })} onCancel={() => setDialog(null)} actions={<>
          <Button variant="ghost" onClick={() => setDialog(null)}>{t('Cancel')}</Button>
          <span className="gz-spacer" />
          <Button onClick={() => { const t = dialog.then; setDialog(null); resetEdits(); t(); }}>{t('Discard')}</Button>
          <Button variant="primary" autoFocus onClick={async () => {
            const t = dialog.then; setDialog(null);
            const ok = current && (!saveableExt(ext(current.path)) || isPasted(current.path)) ? await saveAs() : await doSave(undefined, t);
            if (ok) t();
          }}>{t('Save')}</Button>
        </>}>{t("Your edits will be lost if you don't save them.")}</Dialog>
      )}
      {dialog?.kind === 'lossy' && dialog.path === current?.path && (
        <Dialog title={t('Save over {name}?', { name: baseName(dialog.path) })} onCancel={() => setDialog(null)} actions={<>
          <Button variant="ghost" onClick={() => setDialog(null)}>{t('Cancel')}</Button>
          <span className="gz-spacer" />
          <Button onClick={async () => {
            const { path, then } = dialog; setDialog(null);
            agreed.current.add(path);
            if (await doSave()) then?.();
          }}>{t('Save over it')}</Button>
          <Button variant="primary" autoFocus onClick={async () => {
            const { then } = dialog; setDialog(null);
            if (await saveAs()) then?.();
          }}>{t('Save a copy…')}</Button>
        </>}>{t('This would lose {things}. A copy leaves the original as it is.', { things: listed(dialog.lost.map((l) => t(LOSSES[l]))) })}</Dialog>
      )}
      {dialog?.kind === 'delete' && (
        <Dialog title={t('Delete {name} permanently?', { name: baseName(dialog.path) })} onCancel={() => setDialog(null)} actions={<>
          {/* Away from "Move to Recycle Bin", whose place this question can take: another click there only cancels. */}
          <Button variant="danger" icon="trash" onClick={() => { const p = dialog.path; setDialog(null); delPermanently(p); }}>{t('Delete permanently')}</Button>
          <span className="gz-spacer" />
          <Button variant="ghost" autoFocus onClick={() => setDialog(null)}>{t('Cancel')}</Button>
        </>}>{dialog.noBin ? t("This drive has no Recycle Bin, so this can't be undone.") : t("It won't go to the Recycle Bin, and this can't be undone.")}</Dialog>
      )}
      {dialog?.kind === 'rejects' && (
        <Dialog title={tn(dialog.paths.length, 'Move {n} rejected image to the Recycle Bin?', 'Move {n} rejected images to the Recycle Bin?')} onCancel={() => setDialog(null)} actions={<>
          <span className="gz-spacer" />
          <Button variant="ghost" onClick={() => setDialog(null)}>{t('Cancel')}</Button>
          <Button variant="primary" icon="trash" autoFocus onClick={() => { const ps = dialog.paths; setDialog(null); deleteRejects(ps); }}>{t('Move to Recycle Bin')}</Button>
        </>}>{t('You can restore them from the Recycle Bin, or press Ctrl+Z right after.')}</Dialog>
      )}
      {dialog?.kind === 'export' && original.current && current && (
        <ExportDialog src={original.current.el} edits={savedEdits()} path={current.path}
          defaultDir={isPasted(current.path) && paths.pictures ? paths.pictures : dirName(current.path)}
          prefs={prefs} onPrefs={setPrefs} onExport={exportCopy} onClose={() => setDialog(null)} />
      )}
      {dialog?.kind === 'updates' && <UpdatesDialog onClose={() => setDialog(null)} beforeInstall={(then) => guard(() => { flushRotation.current().then(() => marksSaved(t("So Gazou wasn't updated. Try it again in a moment."))).then((ok) => { if (ok) then(); else setDialog((d) => (d?.kind === 'updates' ? null : d)); }); })} />}
      {dialog?.kind === 'settings' && (
        <SettingsDialog onClose={() => setDialog(null)} onLanguage={speak} theme={theme} onTheme={setTheme} film={film} onFilm={setFilm}
          prefs={prefs} onPrefs={setPrefs} onCheckUpdates={() => setDialog({ kind: 'updates' })} onProblems={() => setDialog({ kind: 'problems' })} />
      )}
      {dialog?.kind === 'problems' && <ProblemsDialog onClose={() => setDialog(null)} />}
      {dialog?.kind === 'trash' && (
        <Dialog title={t('Move {name} to the Recycle Bin?', { name: baseName(dialog.path) })} onCancel={() => setDialog(null)} actions={<>
          <span className="gz-spacer" />
          <Button variant="ghost" onClick={() => setDialog(null)}>{t('Cancel')}</Button>
          <Button variant="primary" icon="trash" autoFocus onClick={() => { const p = dialog.path; setDialog(null); del(p); }}>{t('Move to Recycle Bin')}</Button>
        </>}>{t('You can restore it from the Recycle Bin, or press Ctrl+Z right after.')}</Dialog>
      )}
      {dialog?.kind === 'shortcuts' && (
        <Dialog title={t('Keyboard shortcuts')} onCancel={() => setDialog(null)} actions={<><span className="gz-spacer" /><Button variant="primary" autoFocus onClick={() => setDialog(null)}>{t('Done')}</Button></>}>
          <div className="app-keys">
            {SHORTCUTS.map(([a, keys]) => (
              <div key={a} className="app-keys-row"><span>{t(a)}</span><span className="app-keys-k">
                {keys.split(' / ').map((g, i) => <span key={i}>{i > 0 && <span className="app-keys-or">/</span>}{g.split(', ').map((kk, j) => <span key={j}>{j > 0 && ' '}{/^[a-z…]/.test(kk) || kk.includes(' ') ? <span className="app-keys-or">{t(KEY_WORDS[kk] ?? kk)}</span> : <Kbd keys={kk} />}</span>)}</span>)}
              </span></div>
            ))}
          </div>
        </Dialog>
      )}
    </div>
  );
}
