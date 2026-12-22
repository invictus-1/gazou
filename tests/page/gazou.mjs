// Runs Gazou's page (src/App.tsx) in Node, with made-up files and without a window. What it would draw is
// looked at as data: the title, the message, the question, the strip of pictures.
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { createServer } from 'vite';

const here = path.dirname(fileURLToPath(import.meta.url)), root = path.join(here, '../..');
const vite = await createServer({
  root, configFile: false, appType: 'custom', logLevel: 'error', optimizeDeps: { noDiscovery: true, include: [] },
  server: { middlewareMode: true, hmr: false, ws: false, watch: null },
  resolve: { alias: [{ find: /^react$/, replacement: path.join(here, 'react.mjs') }] },
  oxc: { jsx: { runtime: 'automatic', development: false } },
});
export const load = (file) => vite.ssrLoadModule(file);
export const stop = () => vite.close();
export const wait = (ms = 0) => new Promise((r) => setTimeout(r, ms));

/* ---------- what a browser has ---------- */
// A matrix that turns, mirrors and moves: x' = ax + cy + e, y' = bx + dy + f.
class Matrix {
  constructor(m = [1, 0, 0, 1, 0, 0]) { [this.a, this.b, this.c, this.d, this.e, this.f] = m; }
  multiply(o) { const { a, b, c, d, e, f } = this; return new Matrix([a * o.a + c * o.b, b * o.a + d * o.b, a * o.c + c * o.d, b * o.c + d * o.d, a * o.e + c * o.f + e, b * o.e + d * o.f + f]); }
  translate(x, y) { return this.multiply(new Matrix([1, 0, 0, 1, x, y])); }
  scale(x, y = x) { return this.multiply(new Matrix([x, 0, 0, y, 0, 0])); }
  rotate(deg) { const r = (deg * Math.PI) / 180, s = Math.sin(r), c = Math.cos(r); return this.multiply(new Matrix([c, s, -s, c, 0, 0])); }
  inverse() { const { a, b, c, d, e, f } = this, k = a * d - b * c; return new Matrix([d / k, -b / k, -c / k, a / k, (c * f - d * e) / k, (b * e - a * f) / k]); }
  transformPoint({ x, y }) { return { x: this.a * x + this.c * y + this.e, y: this.b * x + this.d * y + this.f }; }
}
class Canvas {
  constructor() { this.width = 1; this.height = 1; this.dots = {}; this.m = new Matrix(); this.did = []; }
  getContext() {
    const c = this;
    return new Proxy({
      translate(x, y) { c.m = c.m.translate(x, y); }, scale(x, y) { c.m = c.m.scale(x, y); }, rotate(r) { c.m = c.m.rotate((r * 180) / Math.PI); },
      drawImage(src, ...n) {
        c.did.push(...(src.did ?? []), ...(src.holds ? [src.holds] : []));
        if (c.width * c.height > 100) return;
        const [sx, sy, sw, sh, dx, dy, dw, dh] = n.length === 8 ? n : [0, 0, src.width, src.height, n[0], n[1], n[2] ?? src.width, n[3] ?? src.height];
        const back = c.m.inverse();
        for (let y = 0; y < c.height; y++) for (let x = 0; x < c.width; x++) {
          const p = back.transformPoint({ x: x + 0.5, y: y + 0.5 }), u = (p.x - dx) / dw, v = (p.y - dy) / dh;
          if (u >= 0 && u < 1 && v >= 0 && v < 1) c.dots[`${x},${y}`] = src.dots[`${Math.floor(sx + u * sw)},${Math.floor(sy + v * sh)}`];
        }
      },
      getImageData: () => ({ data: new Uint8ClampedArray(4) }), putImageData() { c.did.push('adjusted'); },
      stroke() { c.did.push('drawn'); },
    }, { get: (t, k) => t[k] ?? (() => {}), set: () => true });
  }
  toBlob(done, mime) { setTimeout(() => done(new Blob([`${mime} ${[...new Set(this.did)].join(' ')}${' drawn'.repeat(Math.max(0, this.did.filter((d) => d === 'drawn').length - 1))}`]))); }
}
globalThis.window = globalThis;
globalThis.DOMMatrix = Matrix;
globalThis.DOMPoint = class { constructor(x, y) { Object.assign(this, { x, y }); } };
globalThis.Path2D = class {};
globalThis.innerWidth = 1200; globalThis.innerHeight = 800;
globalThis.document = { documentElement: { dataset: {} }, createElement: () => new Canvas() };
globalThis.getComputedStyle = () => ({ getPropertyValue: () => '#000000' });
globalThis.matchMedia = () => ({ matches: false, addEventListener() {}, removeEventListener() {} });
export const kept = new Map();
globalThis.localStorage = { getItem: (k) => kept.get(k) ?? null, setItem: (k, v) => void kept.set(k, String(v)) };
let keys = new Set();
globalThis.addEventListener = (kind, f) => { if (kind === 'keydown') keys.add(f); };
globalThis.removeEventListener = (kind, f) => { keys.delete(f); };

/* ---------- Gazou ---------- */
const DIR = 'C:\\Pictures';
export const at = (name, dir = DIR) => `${dir}\\${name}`;

/** Starts the page on `names`, with the first one open. `on` replaces what Gazou's other half answers;
 * `plain` is what it answers by itself, and `early` shows the picture before its folder is listed. */
export async function start({ names = ['1.jpg', '2.jpg', '3.jpg'], dir = DIR, prefs = {}, on = {}, launch = 0, early = false } = {}) {
  kept.clear();
  if (Object.keys(prefs).length) kept.set('gazou.prefs', JSON.stringify(prefs));
  let now = 1000;
  const files = new Map(names.map((n) => [at(n, dir), { holds: n, modified: ++now }]));
  const write = (p, holds) => { files.set(p, { holds, modified: ++now }); return facts(p); };
  const facts = (p) => { const f = files.get(p); return { size: f.holds.length, modified: f.modified, stamp: `${f.holds}-${f.modified}`, lossless: true }; };
  const entry = (p) => ({ path: p, name: p.split('\\').pop(), ...facts(p) });
  const folderOf = (p) => p.slice(0, p.lastIndexOf('\\'));
  const list = (p) => {
    const isFile = files.has(p) || /\.\w+$/.test(p), folder = isFile ? folderOf(p) : p.replace(/\\$/, '');
    const all = [...files.keys()].filter((f) => folderOf(f) === folder).sort().map(entry);
    return { folder, files: all, index: Math.max(0, all.findIndex((f) => f.path === p)), base: null };
  };
  const bin = new Map(), said = [], listeners = new Map(), calls = [];
  const plain = {
    launch_path: () => first, wants_settings: () => false, list_folder: ({ path: p }) => list(p), app_paths: () => ({ pasted: 'C:\\Pasted', pictures: null }),
    ratings: () => ({ marks: {}, damaged: [] }), change_rating: ({ flag = 0, stars = 0 }) => ({ flag, stars }), take_rating: () => ({ flag: 0, stars: 0 }), move_rating: () => ({ flag: 0, stars: 0 }),
    rotate_file: ({ path: p, turns }) => write(p, `${files.get(p).holds} turned${turns}`),
    save_image: (bytes, { headers }) => write(decodeURIComponent(headers.path), Buffer.from(bytes).toString()),
    would_lose: () => ({ lost: [], lossless: false }), file_id: ({ path: p }) => `id ${p}`,
    delete_to_trash: ({ path: p }) => { bin.set(p, files.get(p)); files.delete(p); }, restore_from_trash: ({ path: p }) => { files.set(p, bin.get(p)); },
    move_to_folder: ({ path: p, folder }) => { const to = `${folder.replace(/\\$/, '')}\\${p.split('\\').pop()}`; files.set(to, files.get(p)); files.delete(p); return to; },
    viewable: ({ path: p }) => p, thumbnail: ({ path: p }) => p, show_main: () => false, ended_badly: () => null,
    'plugin:window|set_title': ({ value }) => { page.title = value; }, 'plugin:event|listen': ({ event, handler }) => { listeners.set(event, [...(listeners.get(event) ?? []), handler]); return handler; },
    'plugin:dialog|save': () => page.saveTo, 'plugin:dialog|open': () => page.open,
  };
  const backs = new Map(); let n = 0;
  globalThis.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener() {} };
  globalThis.__TAURI_INTERNALS__ = {
    metadata: { currentWindow: { label: 'main' }, currentWebview: { label: 'main' } },
    transformCallback: (f) => { backs.set(++n, f); return n; }, unregisterCallback: (id) => backs.delete(id), convertFileSrc: (p) => `asset:${p}`,
    invoke: async (cmd, args, options) => { calls.push([cmd, args, options]); return (on[cmd] ?? plain[cmd] ?? (() => null))(args, options, plain); },
  };
  const first = at(names[launch], dir);
  // public/early.js: the picture itself first, then its folder.
  globalThis.__gazouEarly = early ? { entry: Promise.resolve({ folder: dir, files: [entry(first)], index: 0, base: null }), folder: __TAURI_INTERNALS__.invoke('list_folder', { path: first, sort: {} }) } : undefined;
  globalThis.Image = class {
    crossOrigin = ''; complete = true; naturalWidth = 200; naturalHeight = 100; width = 200; height = 100; dots = {};
    set src(url) { this.url = url; this.holds = files.get(url.replace(/^asset:|\?v=\d+$/g, ''))?.holds; }
    decode() { return Promise.resolve(); }
  };

  keys = new Set();
  const { default: App } = await load('/src/App.tsx');
  const { mount } = await load(path.join(here, 'react.mjs').replaceAll('\\', '/'));
  let app;
  const inside = (e) => !e || typeof e !== 'object' ? [] : Array.isArray(e) ? e.flatMap(inside) : [e, ...Object.entries(e.props ?? {}).flatMap(([k, v]) => (['children', 'actions', 'footer', 'action'].includes(k) ? inside(v) : []))];
  const all = () => inside(app.tree);
  const text = (e) => (e == null || typeof e === 'boolean' ? '' : typeof e !== 'object' ? String(e) : Array.isArray(e) ? e.map(text).join('') : text(e.props?.children));
  const is = (name) => (e) => e.type === name || e.type?.name === name;
  const page = {
    files, write, calls, plain, said, title: '', saveTo: null, open: null, unpacking: 1,
    stamp: (p) => facts(p).stamp,
    find: (name) => all().find(is(name)),
    findAll: (name) => all().filter(is(name)),
    state: (ok) => app.hooks.map((h) => h.value).find((v) => v && typeof v === 'object' && !Array.isArray(v) && ok(v)),
    get edits() { return page.state((v) => 'marks' in v && 'flipH' in v); },
    get frame() { return page.find('Stage').props.overlay({ left: 0, top: 0, width: 200, height: 100 }).props.children.flat().find((e) => e?.type?.name === 'CropOverlay')?.props; },
    get shown() { return page.find('FileTitle')?.props.name; },
    get strip() { return page.find('Filmstrip')?.props.files.map((f) => f.name).join() ?? ''; },
    get toast() { return text(page.find('Toast')?.props.children); },
    get dialog() { const d = page.find('Dialog'); return d ? `${d.props.title} ${text(d.props.children)}` : ''; },
    async click(label) { const b = inside(page.find('Dialog') ?? app.tree).find((e) => e.props?.onClick && text(e.props.children).trim() === label); if (!b) throw new Error(`no button "${label}"`); b.props.onClick(); await wait(5); },
    async undoToast() { page.find('Toast').props.onAction(); await wait(5); },
    async menu(which, label) {
      all().find((e) => e.props?.label === which).props.onClick({ currentTarget: { getBoundingClientRect: () => ({ left: 0, right: 0, bottom: 0 }) } });
      await wait(5);
      page.find('ContextMenu').props.items.find((i) => i.label?.startsWith(label)).run();
      app.hooks.find((h) => h.value?.items)?.set(null);
      await wait(5);
    },
    async key(k, how = {}) {
      const e = { key: k, code: '', target: {}, ctrlKey: !!how.ctrl, shiftKey: !!how.shift, repeat: !!how.repeat, preventDefault() {}, stopPropagation() {} };
      for (const f of keys) f(e);
      await wait(5);
    },
    async mark(id = Math.random()) {
      if (!page.find('MarkupBar')) await page.key('m');
      const layer = page.find('Stage').props.overlay({ left: 0, top: 0, width: 200, height: 100 }).props.children.flat().find((e) => e?.type?.name === 'MarksLayer');
      layer.props.onAdd({ id, kind: 'arrow', color: '#ff3b30', size: 2, a: [1, 1], b: [9, 9] });
      await wait(5);
    },
    async slide(label, v) { page.find('Slider') ?? await page.key('e'); page.findAll('Slider').find((s) => s.props.label === label).props.onChange(v); await wait(5); },
    async event(name, payload) { for (const h of listeners.get(name) ?? []) backs.get(h)?.({ event: name, id: h, payload }); await wait(5); },
    end() { app.end(); },
  };
  app = mount(App);
  let last;
  app.after = () => {
    const t = page.toast;
    if (t && t !== said.at(-1)) said.push(t);
    const s = page.find('Stage')?.props;
    if (!s?.src || s.src === last) return;
    last = s.src;
    const el = new Image();
    el.src = s.src;
    // Unpacking a picture takes a moment.
    setTimeout(() => { if (!app.ended && page.find('Stage')?.props.src === s.src) page.find('Stage').props.onShown({ src: s.src, w: 200, h: 100, el }); }, page.unpacking);
  };
  app.after();
  await wait(30);
  return page;
}
/** An answer that waits until it's let go. */
export function held(answer) {
  let go, asked = 0;
  const gate = new Promise((r) => { go = r; });
  return { answer: async (...a) => { asked++; await gate; return answer(...a); }, go: async () => { go(); await wait(30); }, get asked() { return asked; } };
}
