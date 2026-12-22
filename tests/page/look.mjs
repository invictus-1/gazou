// Shows Gazou's page in a browser with made-up pictures, for design work: node tests/page/look.mjs, then
// http://localhost:4181/?theme=rose (&settings, &welcome, &culling). Nothing here touches a file.

import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { createServer } from 'vite';

const here = path.dirname(fileURLToPath(import.meta.url)), root = path.join(here, '../..');
function standIn() {
  const ask = new URLSearchParams(location.search);
  if (ask.has('theme')) localStorage.setItem('gazou.theme', JSON.stringify(ask.get('theme')));
  if (ask.has('culling')) localStorage.setItem('gazou.prefs', JSON.stringify({ culling: true }));
  const dir = 'C:\\Pictures\\Autumn', names = Array.from({ length: 24 }, (_, i) => ['01-photo.jpg', '02-photo.jpg', '03-photo.jpg', '04-still.png'][i % 4].replace(/^\d+/, String(i + 1).padStart(2, '0')));
  const files = names.map((name, i) => ({ path: `${dir}\\${name}`, name, size: 2400000 + i * 91000, modified: 1766300000000 + i * 60000, stamp: String(i) }));
  const url = (p) => `/tests/fixtures/${['01-photo.jpg', '02-photo.jpg', '03-photo.jpg', '04-still.png'][(parseInt(p.split('\\').pop(), 10) - 1) % 4]}`;
  let n = 0;
  const answers = {
    launch_path: () => (ask.has('welcome') ? null : files[0].path), wants_settings: () => ask.has('settings'), list_folder: () => ({ folder: dir, files, index: 0, base: null }),
    app_paths: () => ({ pasted: 'C:\\Pasted', pictures: 'C:\\Pictures' }), show_main: () => false, ended_badly: () => null, thumbnail: ({ path: p }) => p, viewable: ({ path: p }) => p,
    file_info: ({ path: p }) => ({ ...files.find((f) => f.path === p), created: 1766300000000, exif: [['Camera', 'Made-up X100'], ['Exposure', '1/250 s'], ['Aperture', 'f/2.8'], ['ISO', '200']] }),
    ratings: () => ({ marks: { [names[0].toLowerCase()]: { flag: 1, stars: 4 }, [names[2].toLowerCase()]: { flag: 2, stars: 0 } }, damaged: [] }), change_rating: (r) => ({ flag: 0, stars: 0, ...r }),
    would_lose: () => ({ lost: ['video', 'info'], lossless: false }), file_id: () => '', window_mode: () => 'last', default_status: () => ({ registered: true, types: [{ label: 'JPEG', exts: ['jpg'], gazou: true }, { label: 'PNG', exts: ['png'], gazou: false }] }),
    problem_log: () => ({ on: true, keeper: 'here', list: [], report: '' }), rotate_file: ({ path: p }) => files.find((f) => f.path === p),
  };
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener() {} };
  window.__TAURI_INTERNALS__ = {
    metadata: { currentWindow: { label: 'main' }, currentWebview: { label: 'main' } }, transformCallback: () => ++n, unregisterCallback() {},
    convertFileSrc: url, invoke: async (name, args) => answers[name]?.(args ?? {}) ?? null,
  };
}
const vite = await createServer({
  root, configFile: path.join(root, 'vite.config.ts'), server: { port: 4181, strictPort: true },
  plugins: [{ name: 'stand-in', transformIndexHtml: { order: 'pre', handler: () => [{ tag: 'script', children: `(${standIn})()`, injectTo: 'head-prepend' }] } }],
});
await vite.listen();
console.log('http://localhost:4181/');
