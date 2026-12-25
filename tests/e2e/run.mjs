// End-to-end checks of a built Gazou: starts it on a copy of tests/fixtures, drives it through
// WebView2's DevTools protocol (keys, mouse, reading the page) and reports each check.
//
//   node tests/e2e/run.mjs path\to\gazou.exe [view | hands]
//
// hands: what takes the clipboard and the Recycle Bin. view: everything else. Without a name both.
//
// The app runs with its own WebView2 profile and data folder in a temporary directory, so the
// settings and ratings of an installed Gazou aren't touched. Checks that write to the clipboard
// only run with GAZOU_E2E_CLIPBOARD=1 (CI sets it), so a local run leaves your clipboard alone.
import { spawn, execFileSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const exe = path.resolve(process.argv[2] ?? 'src-tauri/target/release/gazou.exe');
const here = path.dirname(fileURLToPath(import.meta.url));
const port = 9400 + Math.floor(Math.random() * 400);
const clipboard = process.env.GAZOU_E2E_CLIPBOARD === '1';
const only = process.argv[3], part = (p) => !only || only === p;

const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'gazou-e2e-'));
const dir = path.join(tmp, 'photos');
fs.mkdirSync(dir);
for (const f of fs.readdirSync(path.join(here, '..', 'fixtures'))) {
  if (!f.endsWith('.py') && !f.endsWith('.md')) fs.copyFileSync(path.join(here, '..', 'fixtures', f), path.join(dir, f));
}
// A picture with a short video behind it, as phones make them. Its place in the list matters to the keys below.
fs.writeFileSync(path.join(dir, '05-live.png'), Buffer.concat([fs.readFileSync(path.join(dir, '04-still.png')), Buffer.from('\0\0\0\x18ftypmp42 a made-up video')]));
const has = (f) => fs.existsSync(path.join(dir, f));

const app = spawn(exe, [path.join(dir, '01-photo.jpg')], {
  env: {
    ...process.env,
    GAZOU_E2E_DEBUG_PORT: String(port),
    WEBVIEW2_USER_DATA_FOLDER: path.join(tmp, 'webview'),
    GAZOU_DATA_DIR: path.join(tmp, 'data'),
  },
  stdio: ['ignore', 'pipe', 'pipe'],
});
// Kept for the report if the app doesn't start.
let appLog = '', appExit = null;
app.stdout.on('data', (d) => { appLog += d; });
app.stderr.on('data', (d) => { appLog += d; });
app.on('exit', (code) => { appExit = code; });

const results = [];
const check = (name, ok, detail = '') => {
  results.push({ name, ok });
  console.log(`${ok ? 'PASS' : 'FAIL'} ${name}${detail ? ' — ' + String(detail).slice(0, name === 'run' ? 4000 : 140) : ''}`);
};
const wait = (ms) => new Promise((r) => setTimeout(r, ms));

let ws;
try {
  let list;
  // A first start on a fresh machine (WebView2 setting up its profile) can take a while.
  for (let i = 0; i < 900 && appExit === null; i++) {
    try {
      list = await (await fetch(`http://127.0.0.1:${port}/json`)).json();
      if (list.find((t) => t.type === 'page' && t.url.includes('tauri.localhost'))) break;
    } catch { /* not up yet */ }
    await wait(100);
  }
  const page = list?.find((t) => t.type === 'page' && t.url.includes('tauri.localhost'));
  if (!page) {
    const pages = (list ?? []).map((t) => `${t.type} ${t.url}`).join('; ');
    let procs = '';
    try { procs = execFileSync('tasklist', ['/fo', 'csv', '/nh'], { encoding: 'utf8' }).split(/\r?\n/).filter((l) => /gazou|webview|werfault/i.test(l)).join(' | '); } catch { /* none */ }
    let more = '';
    try {
      more = execFileSync('powershell', ['-NoProfile', '-Command',
        "Get-CimInstance Win32_Process -Filter \"Name='msedgewebview2.exe'\" | Where-Object { $_.CommandLine -notmatch '--type=' } | ForEach-Object { $_.CommandLine }; " +
        "Get-NetTCPConnection -State Listen -ErrorAction SilentlyContinue | Where-Object { $_.LocalPort -ge 9000 } | ForEach-Object { \"$($_.LocalAddress):$($_.LocalPort) pid $($_.OwningProcess)\" }; " +
        `Get-ChildItem -Name '${path.join(tmp, 'webview')}' -ErrorAction SilentlyContinue`], { encoding: 'utf8' }).replace(/\s+/g, ' ');
    } catch (e) { more = String(e); }
    throw new Error(`Gazou did not start (no DevTools page). Exit: ${appExit}. Pages: ${pages || 'none'}. Processes: ${procs || 'none'}. Output: ${appLog.slice(-800) || 'none'}. Browser: ${more}`);
  }
  ws = new WebSocket(page.webSocketDebuggerUrl);
  await new Promise((r, j) => { ws.addEventListener('open', r); ws.addEventListener('error', j); });
  let id = 0;
  const pending = new Map();
  ws.addEventListener('message', (m) => { const d = JSON.parse(m.data); if (pending.has(d.id)) { pending.get(d.id)(d); pending.delete(d.id); } });
  const send = (method, params = {}) => new Promise((r) => { const i = ++id; pending.set(i, r); ws.send(JSON.stringify({ id: i, method, params })); });
  const ev = async (expr) => {
    const r = await send('Runtime.evaluate', { expression: expr, returnByValue: true, awaitPromise: true });
    return r.result?.result?.value ?? r.result?.exceptionDetails?.exception?.description;
  };
  const KEYS = { ArrowRight: [39, 'ArrowRight'], ArrowLeft: [37, 'ArrowLeft'], Escape: [27, 'Escape'], Delete: [46, 'Delete'], Home: [36, 'Home'], End: [35, 'End'], Enter: [13, 'Enter'], F5: [116, 'F5'], Tab: [9, 'Tab'] };
  async function key(k, mods = []) {
    const modifiers = (mods.includes('shift') ? 8 : 0) | (mods.includes('ctrl') ? 2 : 0);
    const digit = /^[0-9]$/.test(k);
    const [code, codeName] = KEYS[k] ?? [k.toUpperCase().charCodeAt(0), digit ? 'Digit' + k : 'Key' + k.toUpperCase()];
    const text = k.length === 1 && !mods.includes('ctrl') ? k : undefined;
    await send('Input.dispatchKeyEvent', { type: text ? 'keyDown' : 'rawKeyDown', key: k, code: codeName, windowsVirtualKeyCode: code, modifiers, text });
    await send('Input.dispatchKeyEvent', { type: 'keyUp', key: k, code: codeName, windowsVirtualKeyCode: code, modifiers });
  }
  const mouse = (type, x, y, button = 'left', extra = {}) => send('Input.dispatchMouseEvent', { type, x, y, button, clickCount: 1, ...extra });
  async function drag(x1, y1, x2, y2) {
    await mouse('mouseMoved', x1, y1, 'none');
    await mouse('mousePressed', x1, y1, 'left');
    for (let i = 1; i <= 10; i++) await mouse('mouseMoved', x1 + ((x2 - x1) * i) / 10, y1 + ((y2 - y1) * i) / 10, 'left', { buttons: 1 });
    await mouse('mouseReleased', x2, y2, 'left');
  }
  const title = () => ev("document.querySelector('.gz-filetitle')?.title ?? ''");
  const toast = () => ev("document.querySelector('.app-toast')?.textContent ?? ''");
  const imgSrc = () => ev("[...document.querySelectorAll('.gz-stage img')].map(i => i.src).pop() ?? ''");
  const film = () => ev("[...document.querySelectorAll('.gz-film .gz-thumb')].map(b => b.title).join(',')");
  // Waits for a notice with this text; another one may still be showing.
  const toastSays = (re, ms = 8000) => until(async () => re.test(await toast()), ms);
  const until = async (fn, ms = 4000) => { const end = Date.now() + ms; let v; while (Date.now() < end) { v = await fn(); if (v) return v; await wait(100); } return v; };
  const open04 = async () => { await ev("[...document.querySelectorAll('.gz-film .gz-thumb')].find(b => b.title === '04-still.png').click(); 1"); await until(async () => (await title()).includes('04-still')); await wait(700); };
  const imgRect = () => ev("(() => { const r = [...document.querySelectorAll('.gz-stage img.app-img')].pop()?.getBoundingClientRect(); return r && { x: r.x, y: r.y, w: r.width, h: r.height }; })()");

  await until(async () => (await imgSrc()).length > 0, 8000);
  check('opens the launch image from a mapped drive', (await imgSrc()).includes('gazou.example'), await imgSrc());
  // The launch image shows first; the rest of the folder follows.
  await until(async () => (await film()).split(',').length >= 3, 8000);
  check('lists the folder by name when no Explorer window shows it', (await film()).startsWith('01-photo.jpg,02-photo.jpg,03-photo.jpg'), await film());

  if (part('view')) {
  // The keyboard and a screen reader. The window is on a desktop without the keyboard, so the page is told that it has it.
  await send('Emulation.setFocusEmulationEnabled', { enabled: true });
  const alt = () => ev("[...document.querySelectorAll('.gz-stage img.app-img')].pop()?.alt ?? ''");
  check('the picture has its name', (await alt()) === '01-photo.jpg', await alt());
  await key('ArrowRight'); await until(async () => (await alt()) === '02-photo.jpg');
  const said = await ev("[...document.querySelectorAll('[aria-live=polite][aria-atomic=true]')].map((e) => e.textContent).join()");
  check('the next picture is announced, with its place', /^02-photo\.jpg2 \/ \d+$/.test(said) && (await alt()) === '02-photo.jpg', `${said} | ${await alt()}`);
  // Where Tab goes, once around and further: every place outside the question.
  const outside = async (times) => {
    const got = new Set();
    for (let i = 0; i < times; i++) {
      await key('Tab');
      got.add(await ev("(() => { const f = document.activeElement; return f === document.body || f.closest('[role=dialog]') ? '' : f.getAttribute('aria-label') || f.outerHTML.slice(0, 60); })()"));
    }
    return [...got].filter(Boolean).join();
  };
  const inQuestion = () => ev("!!document.activeElement.closest('[role=dialog]')");
  const more = "document.querySelector('.gz-toolbar [aria-label=More]')";
  await ev(`${more}.focus(); ${more}.click(); 1`);
  await until(() => ev("!!document.querySelector('.gz-menu')"));
  await ev("[...document.querySelectorAll('.gz-menu-item')].find(b => b.textContent.startsWith('Settings')).click(); 1");
  await until(() => ev("!!document.querySelector('[role=dialog]')"));
  check('Settings open with the keyboard in them', await inQuestion(), await ev('document.activeElement.outerHTML.slice(0, 100)'));
  const left = await outside(await ev("document.querySelectorAll('[role=dialog] :is(button, input, select, a, textarea)').length + 5"));
  check('Tab stays in Settings', left === '', left);
  await key('Escape'); await until(() => ev("!document.querySelector('[role=dialog]')"));
  check('closing Settings gives the keyboard back to More', await ev(`document.activeElement === ${more} && !document.querySelector('[inert]')`), await ev('document.activeElement.outerHTML.slice(0, 100)'));
  await ev('document.activeElement.blur(); 1');
  await key('Delete', ['shift']); await until(() => ev("!!document.querySelector('[role=dialog]')"));
  const cancel = await ev("document.activeElement.textContent === 'Cancel'"), away = await outside(6);
  check('Tab stays in the question before deleting', cancel && away === '', `${cancel} ${away}`);
  await key('Escape'); await until(() => ev("!document.querySelector('[role=dialog]')"));
  await key('ArrowLeft'); await until(async () => (await title()).includes('01-photo'));
  await send('Emulation.setFocusEmulationEnabled', { enabled: false });

  await ev("location.href = 'https://example.com/'; 1");
  await wait(1500);
  check('refuses to navigate away from Gazou', (await ev('location.host')) === 'tauri.localhost', await ev('location.href'));
  await until(async () => (await imgSrc()).length > 0, 8000);

  // Rotation is written to the JPEG, and undone.
  await key('r');
  check('rotates and saves a JPEG', !!(await toastSays(/Rotated and saved/)), await toast());
  await key('z', ['ctrl']); await wait(1200);

  // Sort by date taken (from the fixtures' EXIF: 02, 03, 01).
  await ev("localStorage.setItem('gazou.prefs', JSON.stringify({ ...JSON.parse(localStorage.getItem('gazou.prefs') || '{}'), sortBy: 'taken' })); location.reload(); 1");
  await until(async () => (await film()).length > 0, 8000);
  await wait(800);
  check('sorts by date taken', (await film()).startsWith('02-photo.jpg,03-photo.jpg,01-photo.jpg'), await film());
  await ev("localStorage.setItem('gazou.prefs', JSON.stringify({ ...JSON.parse(localStorage.getItem('gazou.prefs') || '{}'), sortBy: 'name' })); location.reload(); 1");
  await until(async () => (await film()).length > 0, 8000);
  await wait(800);

  // Camera RAW: the embedded preview, turned the way the camera was held (portrait).
  if (has('05-camera.nef')) {
    await key('Home'); await wait(300);
    for (let i = 0; i < 4; i++) { await key('ArrowRight'); await wait(250); }
    await until(async () => (await title()).includes('05-camera'));
    await until(async () => (await imgSrc()).includes('converted'), 6000);
    const dims = await ev("(() => { const i = [...document.querySelectorAll('.gz-stage img.app-img')].pop(); return i ? i.naturalWidth + 'x' + i.naturalHeight : ''; })()");
    check('shows a RAW file through its embedded preview, upright', dims === '2000x3000', `${await title()} ${dims}`);
  }

  // HEIC: shown through Windows' codec, or a clear message when the codec isn't installed.
  if (has('06-photo.heic')) {
    await key('End'); await wait(300);
    await until(async () => (await title()).includes('06-photo'));
    const shown = await until(async () => (await imgSrc()).includes('converted') || /HEIC/.test(await toast()), 8000);
    if ((await imgSrc()).includes('converted')) {
      // The RAW file before it was converted too, so this waits for the picture itself.
      const size = () => ev("(() => { const i = [...document.querySelectorAll('.gz-stage img.app-img')].pop(); return i ? i.naturalWidth + 'x' + i.naturalHeight : ''; })()");
      await until(async () => (await size()) === '1200x1600', 8000);
      const dims = await size();
      check('shows HEIC upright', dims === '1200x1600', dims);
    } else {
      check('explains the missing HEIC codec', !!shown, `${await toast()} | ${await ev("document.querySelector('.gz-stage-error')?.textContent ?? ''")}`);
    }
  }

  }
  const panes = () => ev("[...document.querySelectorAll('.app-compare-name')].map(n => n.textContent).join(',')");

  // Pick and reject start switched off; P offers to turn them on.
  await key('Home'); await wait(600);
  check('pick and reject start hidden', !(await ev("!!document.querySelector('.app-rating')")));
  await key('p');
  check('P says pick and reject is off', !!(await toastSays(/Pick and reject is off/)), await toast());
  await ev("[...document.querySelectorAll('.app-toast button')].find(b => b.textContent === 'Turn on').click(); 1"); await wait(400);
  check('Turn on shows the pick and reject buttons', !!(await ev("!!document.querySelector('.app-rating')")));

  if (part('view')) {
  // Pick moves on; a filter shows only picks.
  await key('p'); await wait(600);
  check('Pick marks the image and moves on', (await title()).includes('02-photo'), await title());
  const ratingsFile = path.join(tmp, 'data', 'ratings.json');
  check('ratings are saved in Gazou\'s data folder', fs.existsSync(ratingsFile) && fs.readFileSync(ratingsFile, 'utf8').includes('01-photo.jpg'));
  await ev("document.querySelector('[aria-label=\"Sort and filter\"]').click(); 1"); await wait(300);
  await ev("[...document.querySelectorAll('.gz-menu-item')].find(b => b.textContent.startsWith('Picks')).click(); 1"); await wait(600);
  check('the Picks filter shows only picks', (await film()) === '01-photo.jpg', await film());
  await ev("document.querySelector('[aria-label=\"Sort and filter\"]').click(); 1"); await wait(300);
  await ev("[...document.querySelectorAll('.gz-menu-item')].find(b => b.textContent.startsWith('All images')).click(); 1"); await wait(600);
  await key('5', ['ctrl']); await wait(300);
  check('Ctrl+5 gives five stars', (await ev("document.querySelectorAll('.app-star.is-on').length")) === 5);

  }

  // Markup: a rectangle, then undo.
  await key('Home'); await wait(800);
  await key('m'); await wait(300);
  check('M opens the markup tools', !!(await ev("!!document.querySelector('.app-markbar')")));
  await ev("document.querySelector('[aria-label^=\"Rectangle\"]').click(); 1");
  const r = await imgRect();
  await drag(r.x + r.w * 0.2, r.y + r.h * 0.2, r.x + r.w * 0.6, r.y + r.h * 0.6);
  await wait(300);
  check('draws a rectangle', (await ev("document.querySelectorAll('.app-marks-svg g[data-mark]').length")) === 1);
  await ev("document.querySelector('[aria-label=\"Text\"]').click(); 1");
  await mouse('mousePressed', r.x + r.w * 0.3, r.y + r.h * 0.75); await mouse('mouseReleased', r.x + r.w * 0.3, r.y + r.h * 0.75);
  await wait(200);
  await send('Input.insertText', { text: 'Hello' });
  await key('Enter'); await wait(300);
  check('adds text', (await ev("[...document.querySelectorAll('.app-marks-svg text')].map(t => t.textContent).join()")) === 'Hello');
  if (clipboard) {
    await key('c', ['ctrl']);
    check('Ctrl+C copies the edited image', !!(await toastSays(/Copied the edited image/)), await toast());
  }
  await key('z', ['ctrl']); await wait(200);
  check('Ctrl+Z removes the last mark', (await ev("document.querySelectorAll('.app-marks-svg text').length")) === 0);
  if (part('view')) {
  // Saving keeps the photo's EXIF (camera, GPS) with the orientation reset.
  await key('Escape'); await wait(200);
  await key('s', ['ctrl']);
  check('saves the marked-up JPEG', !!(await toastSays(/Saved 01-photo/)), await toast());
  const saved = fs.readFileSync(path.join(dir, '01-photo.jpg'));
  check('the saved JPEG keeps its photo information', saved.includes(Buffer.from('TestCam')) && (saved.includes(Buffer.from([0x25, 0x88])) || saved.includes(Buffer.from([0x88, 0x25]))));

  // Blur hides what's under it in the saved file, and only there.
  await open04();
  await key('m'); await wait(300);
  await ev("document.querySelector('[aria-label^=\"Blur\"]').click(); 1");
  const rb = await imgRect();
  await drag(rb.x + rb.w * 0.1, rb.y + rb.h * 0.1, rb.x + rb.w * 0.6, rb.y + rb.h * 0.6);
  await wait(300); await key('Escape'); await wait(200);
  // The detail (largest step between neighbouring pixels) in each half of the picture.
  const detail = () => ev(`(async () => {
    const i = new Image(); i.crossOrigin = 'anonymous'; i.src = [...document.querySelectorAll('.gz-stage img.app-img')].pop().src; await i.decode();
    const c = document.createElement('canvas'); c.width = i.naturalWidth; c.height = i.naturalHeight; const g = c.getContext('2d'); g.drawImage(i, 0, 0);
    const steps = (x, y, w, h) => { const W = Math.round(c.width * w), d = g.getImageData(c.width * x, c.height * y, W, c.height * h).data; let m = 0; for (let p = 4; p < d.length; p += 4) if ((p / 4) % W) m = Math.max(m, Math.abs(d[p] - d[p - 4]), Math.abs(d[p + 1] - d[p - 3])); return m; };
    return [steps(0.12, 0.12, 0.46, 0.46), steps(0.65, 0.1, 0.3, 0.8)].join();
  })()`);
  const sharp = await detail();
  await key('s', ['ctrl']); await toastSays(/Saved 04-still/); await wait(1200);
  const hidden = await detail();
  check('blur hides what is under it in the saved file', Number(hidden.split(',')[0]) * 3 < Number(sharp.split(',')[0]) && hidden.split(',')[1] === sharp.split(',')[1], `${sharp} -> ${hidden}`);
  await key('Home'); await until(async () => (await title()).includes('01-photo')); await wait(500);

  // Export dialog works out a file size.
  // The saved photo reloads first; Export opens once it's on screen again.
  await until(async () => { if (await ev("!!document.querySelector('.app-export-estimate')")) return true; await key('e', ['ctrl']); await wait(400); return false; }, 8000);
  const estimate = await until(async () => /About \d/.test(await ev("document.querySelector('.app-export-estimate')?.textContent ?? ''")), 6000);
  check('Export shows the size of the copy', !!estimate, await ev("document.querySelector('.app-export-estimate')?.textContent ?? ''"));
  await key('Escape'); await wait(200);

  // Colour picker: a magnifier follows the cursor.
  await key('k'); await wait(200);
  const r2 = await imgRect();
  await mouse('mouseMoved', r2.x + r2.w / 2, r2.y + r2.h / 2, 'none'); await wait(200);
  check('K shows the colour picker', /#[0-9a-f]{6}/.test(await ev("document.querySelector('.app-loupe-hex')?.textContent ?? ''")), await ev("document.querySelector('.app-loupe-hex')?.textContent ?? ''"));
  await key('Escape'); await wait(200);

  // Compare: two panes, the right one follows ← →.
  await key('s'); await wait(800);
  check('S compares side by side', (await panes()) === '01-photo.jpg,02-photo.jpg', await panes());
  await key('ArrowRight'); await wait(600);
  check('← → change the right side', (await panes()) === '01-photo.jpg,03-photo.jpg', await panes());
  await key('Escape'); await wait(400);
  } else {
    // Back to a picture without marks, and on to the third, where comparing would have ended.
    await key('z', ['ctrl']); await until(async () => (await ev("document.querySelectorAll('.app-marks-svg g[data-mark]').length")) === 0);
    await key('Escape'); await wait(200);
    await ev("[...document.querySelectorAll('.gz-film .gz-thumb')].find(b => b.title === '03-photo.jpg').click(); 1"); await until(async () => (await title()).includes('03-photo')); await wait(500);
  }

  const open = async (name) => { await ev(`[...document.querySelectorAll('.gz-film .gz-thumb')].find(b => b.title === '${name}')?.click(); 1`); await until(async () => (await title()).includes(name)); await wait(300); };

  if (part('hands')) {
  // Reject, then move rejects to the Recycle Bin, then undo.
  await key('x'); await wait(500);
  await ev("document.querySelector('[aria-label=\"Sort and filter\"]').click(); 1"); await wait(300);
  await ev("[...document.querySelectorAll('.gz-menu-item')].find(b => b.textContent.startsWith('Move rejects')).click(); 1"); await wait(300);
  await ev("[...document.querySelectorAll('[role=dialog] button')].find(b => /Recycle/.test(b.textContent)).click(); 1");
  await until(async () => /Moved 1 rejected/.test(await toast()));
  check('moves rejects to the Recycle Bin', !has('03-photo.jpg') && !(await film()).includes('03-photo'), await film());
  await key('z', ['ctrl']);
  await until(async () => (await film()).includes('03-photo'), 5000);
  check('Ctrl+Z brings them back', has('03-photo.jpg'), await film());

  // Settings: Reject sends straight to the Recycle Bin, Pick moves into a "Picks" folder.
  const setSelect = (label, value) => ev(`(() => { const s = document.querySelector('select[aria-label="${label}"]'); if (!s) return ''; const set = Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, 'value').set; set.call(s, '${value}'); s.dispatchEvent(new Event('change', { bubbles: true })); return s.value; })()`);
  await key(',', ['ctrl']); await wait(500);
  const chosen = [await setSelect('When you reject', 'recycle'), await setSelect('When you pick', 'move')].join();
  check('Settings choose what Pick and Reject do', chosen === 'recycle,move', chosen);
  await key('Escape'); await wait(400);
  await open('02-photo.jpg');
  await key('x');
  await toastSays(/Recycle Bin/);
  check('Reject can send an image straight to the Recycle Bin', !has('02-photo.jpg') && !(await film()).includes('02-photo'), await film());
  await key('z', ['ctrl']);
  await until(async () => has('02-photo.jpg') && (await film()).includes('02-photo'), 5000);
  check('Ctrl+Z brings the rejected image back', has('02-photo.jpg'), await film());
  await open('04-still.png');
  await key('p');
  await toastSays(/moved to Picks/);
  const picked = path.join(dir, 'Picks', '04-still.png');
  check('Pick can move an image into a Picks folder', fs.existsSync(picked) && !has('04-still.png') && !(await film()).includes('04-still'), await film());
  await key('z', ['ctrl']);
  await until(async () => has('04-still.png'), 5000);
  check('Ctrl+Z moves the pick back', has('04-still.png') && !fs.existsSync(picked));
  await until(async () => (await title()).includes('04-still')); // it is shown again, and only then does the next click count

  }

  if (part('view')) {
  // Saving over a picture that would lose something asks first, and Cancel leaves it alone.
  await open('05-live.png');
  const live = () => fs.readFileSync(path.join(dir, '05-live.png'));
  const before = live();
  const dialog = () => ev("document.querySelector('[role=dialog]')?.textContent ?? ''");
  const press = (name) => ev(`[...document.querySelectorAll('[role=dialog] button')].find(b => b.textContent === '${name}')?.click(); 1`);
  await key('h'); await wait(500);
  await key('s', ['ctrl']);
  check('asks before a save loses the video in a picture', !!(await until(async () => /Save over 05-live\.png\?.*short video/s.test(await dialog()))),
    `${await dialog()} | ${await title()} | ${await toast()} | ${await ev("JSON.stringify({ focus: document.activeElement?.outerHTML.slice(0, 120), bar: document.querySelector('.gz-filetitle')?.parentElement?.textContent, img: [...document.querySelectorAll('.gz-stage img')].map((i) => [i.src.slice(-40), i.naturalWidth, i.className]) })")}`);
  await press('Cancel'); await wait(500);
  check('Cancel leaves the picture as it was', live().equals(before));
  await key('s', ['ctrl']); await until(dialog);
  await press('Save over it');
  check('Save over it saves', !!(await toastSays(/Saved 05-live/)) && !live().includes('ftyp'), await toast());

  // A start of its own in each language: what the page and Gazou's Rust half say, and that a choice is kept.
  const start = async (lang, ask) => {
    const at = port + 500, home = path.join(tmp, 'languages');
    const one = spawn(exe, [path.join(dir, '01-photo.jpg')], { stdio: 'ignore', env: { ...process.env, GAZOU_E2E_DEBUG_PORT: String(at), GAZOU_E2E_LANG: lang, WEBVIEW2_USER_DATA_FOLDER: path.join(home, 'webview'), GAZOU_DATA_DIR: path.join(home, 'data') } });
    try {
      const there = await until(async () => { try { return (await (await fetch(`http://127.0.0.1:${at}/json`)).json()).find((t) => t.type === 'page' && t.url.includes('tauri.localhost')); } catch { return null; } }, 60000);
      const s = new WebSocket(there.webSocketDebuggerUrl);
      await new Promise((r, j) => { s.addEventListener('open', r); s.addEventListener('error', j); });
      const say = (expression) => new Promise((r) => { s.addEventListener('message', (m) => r(JSON.parse(m.data).result?.result?.value), { once: true }); s.send(JSON.stringify({ id: 1, method: 'Runtime.evaluate', params: { expression, returnByValue: true, awaitPromise: true } })); });
      await until(() => say("!!document.querySelector('.gz-iconbtn')"), 30000);
      const got = await say(ask);
      s.close();
      return got;
    } finally {
      const gone = new Promise((r) => one.on('exit', r)); one.kill(); await gone; await wait(700); // WebView2 lets go of its folder a moment later
    }
  };
  const SAYS = "(async () => { const said = await window.__TAURI_INTERNALS__.invoke('move_to_folder', { path: 'Z:/none/none.png', folder: 'none' }).then(() => '', String); return [document.documentElement.lang, [...document.querySelectorAll('[aria-label]')].map((e) => e.getAttribute('aria-label')).join('|'), said].join('\\n'); })()";
  const words = (l, half) => JSON.parse(fs.readFileSync(path.join(here, '../..', half, 'lang', `${l}.json`), 'utf8'));
  for (const l of ['de', 'es', 'ru', 'zh', 'ja', 'ko']) {
    const got = String(await start({ de: 'de-AT', zh: 'zh-TW' }[l] ?? l, SAYS));
    check(`starts in ${l}`, got.startsWith(l) && got.includes(words(l, 'src')['Rotate left']) && got.includes(words(l, 'src-tauri')['Choose a full folder path.']), got);
  }
  check('starts in English where the language is another one', String(await start('pt-BR', SAYS)).startsWith('en\n'));
  await start('de', "window.__TAURI_INTERNALS__.invoke('set_language', { choice: 'ja' }).then((l) => l.lang)");
  const kept = String(await start('de', SAYS));
  check('a language chosen in Settings is kept', kept.startsWith('ja\n') && kept.includes(words('ja', 'src-tauri')['Choose a full folder path.']), kept);

  }

  if (clipboard && part('hands')) {
    // Paste: a copied picture opens as a new image.
    execFileSync('powershell', ['-NoProfile', '-Command', `Add-Type -AssemblyName System.Windows.Forms, System.Drawing; [System.Windows.Forms.Clipboard]::SetImage([System.Drawing.Image]::FromFile('${path.join(dir, '04-still.png').replace(/'/g, "''")}'))`]);
    await key('v', ['ctrl']);
    check('Ctrl+V opens a copied picture', /^Pasted /.test(await until(async () => ((await title()).startsWith('Pasted ') ? await title() : ''), 6000)), await title());
  }
} catch (e) {
  check('run', false, e?.message ?? e);
} finally {
  try { ws?.close(); } catch { /* closed */ }
  app.kill();
  await wait(500);
  try { fs.rmSync(tmp, { recursive: true, force: true }); } catch { /* still locked: the OS cleans temp */ }
}
const failed = results.filter((r) => !r.ok).length;
console.log(`\n${results.length - failed} passed, ${failed} failed`);
process.exit(failed ? 1 : 0);
