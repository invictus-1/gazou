// Shows Gazou's page in a browser with made-up pictures, for design work: node tests/page/look.mjs, then
// http://localhost:4181/?theme=rose (&settings, &welcome, &culling, &lang=de). Nothing here touches a file.
// With LONG=1 every translation is made 40 % longer, to see what doesn't fit.

import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { createServer } from 'vite';

const here = path.dirname(fileURLToPath(import.meta.url)), root = path.join(here, '../..');
function standIn() {
  const ask = new URLSearchParams(location.search);
  if (ask.has('theme')) localStorage.setItem('gazou.theme', JSON.stringify(ask.get('theme')));
  if (ask.has('lang')) { window.__gazouLang = ask.get('lang'); sessionStorage.removeItem('gazou.lang'); }
  if (ask.has('culling')) localStorage.setItem('gazou.prefs', JSON.stringify({ culling: true }));
  const dir = 'C:\\Pictures\\Autumn', names = Array.from({ length: 24 }, (_, i) => ['01-photo.jpg', '02-photo.jpg', '03-photo.jpg', '04-still.png'][i % 4].replace(/^\d+/, String(i + 1).padStart(2, '0')));
  const files = names.map((name, i) => ({ path: `${dir}\\${name}`, name, size: 2400000 + i * 91000, modified: 1766300000000 + i * 60000, stamp: String(i) }));
  const url = (p) => `/tests/fixtures/${['01-photo.jpg', '02-photo.jpg', '03-photo.jpg', '04-still.png'][(parseInt(p.split('\\').pop(), 10) - 1) % 4]}`;
  let n = 0;
  const said = (text) => window.__rust[window.__gazouLang]?.[text] ?? text;
  const answers = {
    launch_path: () => (ask.has('welcome') ? null : files[0].path), wants_settings: () => ask.has('settings'), list_folder: () => ({ folder: dir, files, index: 0, base: null }),
    app_paths: () => ({ pasted: 'C:\\Pasted', pictures: 'C:\\Pictures' }), show_main: () => false, ended_badly: () => null, 'plugin:app|version': () => '0.8.4', thumbnail: ({ path: p }) => p, viewable: ({ path: p }) => p,
    file_info: ({ path: p }) => ({ ...files.find((f) => f.path === p), created: 1766300000000, exif: [['Camera', 'Made-up X100'], ['Exposure', '1/250 s  f/2.8  ISO 200'], ['Lens', '50 mm f/2'], ['Focal length', '50 mm']] }),
    ratings: () => ({ marks: { [names[0].toLowerCase()]: { flag: 1, stars: 4 }, [names[2].toLowerCase()]: { flag: 2, stars: 0 } }, damaged: [] }), change_rating: (r) => ({ flag: 0, stars: 0, ...r }),
    would_lose: () => ({ lost: ['video', 'info'], lossless: false }), file_id: () => '', window_mode: () => 'last', default_status: () => ({ registered: true, types: [{ label: 'JPEG', exts: ['jpg'], gazou: true }, { label: 'PNG', exts: ['png'], gazou: false }] }),
    language: () => ({ choice: '', lang: window.__gazouLang ?? 'en' }), set_language: ({ choice }) => ({ choice, lang: choice || 'en' }),
    problem_log: () => ({ on: true, keeper: 'here', report: 'Gazou, a made-up report', list: [
      ["Saving a picture", "Windows couldn't write the file. If there was one, it's as it was.", "Check that the disk isn't full, that the file isn't read-only, and that no other program has it open.", 3],
      ["Your picks and stars", "The file they're in was damaged, so Gazou began a new one. The damaged one was kept beside it.", "Ask whoever helps you with Gazou before you mark many pictures again.", 1],
    ].map(([place, what, fix, times], i) => ({ when: `2026-12-2${i} 14:0${i}`, version: '0.8.4', place: said(place), what: said(what), fix: said(fix), code: 20 + i, detail: '', spot: '', times })) }), rotate_file: ({ path: p }) => files.find((f) => f.path === p),
  };
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener() {} };
  window.__TAURI_INTERNALS__ = {
    metadata: { currentWindow: { label: 'main' }, currentWebview: { label: 'main' } }, transformCallback: () => ++n, unregisterCallback() {},
    convertFileSrc: url, invoke: async (name, args) => answers[name]?.(args ?? {}) ?? null,
  };
}
/** Half as many letters again at the end of each text's last words, places left alone. */
export function longer(json) {
  const stretch = (s) => { const w = s.replace(/\{\w+\}|\*\*|[.…?!:,()]/g, '').trim(), n = Math.ceil(s.length * 0.4); return s.replace(/([.…?!:]*)$/, (w.length > 12 ? ' ' : '') + (w + ' ' + w).slice(0, n).trim() + '$1'); };
  return JSON.stringify(Object.fromEntries(Object.entries(JSON.parse(json)).map(([k, v]) => [k, Array.isArray(v) ? v.map(stretch) : stretch(v)])));
}
// What Gazou's Rust half says, for the list of problems.
const rust = Object.fromEntries(['de', 'es', 'ru', 'zh', 'ja', 'ko'].map((l) => { const f = fs.readFileSync(path.join(root, 'src-tauri/lang', `${l}.json`), 'utf8'); return [l, JSON.parse(process.env.LONG === '1' ? longer(f) : f)]; }));
const vite = await createServer({
  root, configFile: path.join(root, 'vite.config.ts'), server: { port: 4181, strictPort: true },
  plugins: [{ name: 'longer', enforce: 'pre', transform: (code, id) => (process.env.LONG === '1' && /[\\/]src[\\/]lang[\\/]\w+\.json$/.test(id) ? longer(code) : null) }, { name: 'stand-in', transformIndexHtml: { order: 'pre', handler: () => [{ tag: 'script', children: `window.__rust = ${JSON.stringify(rust)}; (${standIn})()`, injectTo: 'head-prepend' }] } }],
});
await vite.listen();
console.log('http://localhost:4181/');
