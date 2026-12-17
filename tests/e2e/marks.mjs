// Picks and stars with two real Gazou windows on the same folder, and when their file is damaged,
// can't be saved, or a window ends in the middle of saving.
//
//   node tests/e2e/marks.mjs path\to\gazou.exe
//
// With GAZOU_E2E_SMALL_DRIVE=X:\ (a small drive nobody needs) it also fills that up and saves there.
//
// Like run.mjs it uses its own temporary folders, never those of an installed Gazou.
import { execFileSync, spawn } from 'node:child_process';
import fs from 'node:fs';
import net from 'node:net';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const exe = path.resolve(process.argv[2] ?? 'src-tauri/target/release/gazou.exe');
const fixtures = path.join(path.dirname(fileURLToPath(import.meta.url)), '..', 'fixtures');
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'gazou-marks-'));
const photos = path.join(tmp, 'photos');
let data = path.join(tmp, 'data'), file = path.join(data, 'ratings.json');
fs.mkdirSync(photos); fs.mkdirSync(data);
for (const f of ['01-photo.jpg', '02-photo.jpg', '03-photo.jpg']) fs.copyFileSync(path.join(fixtures, f), path.join(photos, f));

const wait = (ms) => new Promise((r) => setTimeout(r, ms));
const until = async (fn, ms = 8000) => { const end = Date.now() + ms; let v; do { v = await fn(); if (v) return v; await wait(100); } while (Date.now() < end); return v; };
// The browser part of a closed window needs a moment before its profile can be used again.
const rest = async (code) => { await wait(1200); return code; };
let passed = 0, failed = 0;
const check = (name, ok, detail = '') => { if (ok) passed++; else failed++; console.log(`${ok ? 'PASS' : 'FAIL'} ${name}${ok ? '' : ' - ' + String(detail).slice(0, 3000)}`); };
const open = new Set();

async function start(profile, shot = '01-photo.jpg') {
  const port = await new Promise((r) => { const s = net.createServer().listen(0, '127.0.0.1', () => { const p = s.address().port; s.close(() => r(p)); }); });
  const child = spawn(exe, [path.join(photos, shot)], { stdio: 'ignore', env: { ...process.env, GAZOU_DATA_DIR: data, GAZOU_E2E_DEBUG_PORT: String(port), WEBVIEW2_USER_DATA_FOLDER: path.join(tmp, profile) } });
  const gone = new Promise((r) => child.on('exit', r));
  open.add(child); gone.then(() => open.delete(child));
  const page = await until(async () => { try { return (await (await fetch(`http://127.0.0.1:${port}/json`)).json()).find((t) => t.type === 'page' && t.url.includes('tauri.localhost')); } catch { return null; } }, 90000);
  if (!page) throw new Error('Gazou did not start');
  const ws = new WebSocket(page.webSocketDebuggerUrl);
  await new Promise((r, j) => { ws.onopen = r; ws.onerror = j; });
  let id = 0; const pending = new Map();
  ws.onmessage = (m) => { const d = JSON.parse(m.data); pending.get(d.id)?.(d); pending.delete(d.id); };
  const send = (method, params = {}) => new Promise((r) => { pending.set(++id, r); ws.send(JSON.stringify({ id, method, params })); });
  const ev = async (expression) => { const r = (await send('Runtime.evaluate', { expression, returnByValue: true, awaitPromise: true })).result; return r?.exceptionDetails ? `error: ${r.exceptionDetails.exception?.description}` : r?.result?.value; };
  const w = {
    child, gone, ev,
    dialog: () => ev("document.querySelector('[role=dialog]')?.innerText ?? ''"),
    toast: () => ev("document.querySelector('.app-toast')?.textContent ?? ''"),
    stars: () => ev("document.querySelectorAll('.app-star.is-on').length"),
    key: async (k, code, vk, ctrl = false) => { for (const type of ['rawKeyDown', 'keyUp']) await send('Input.dispatchKeyEvent', { type, key: k, code, windowsVirtualKeyCode: vk, modifiers: ctrl ? 2 : 0 }); },
    shot: async () => Buffer.from((await send('Page.captureScreenshot')).result.data, 'base64'),
    star: (n) => w.key(String(n), `Digit${n}`, 48 + n, true),
    call: (c, a) => ev(`window.__TAURI_INTERNALS__.invoke(${JSON.stringify(c)}, ${JSON.stringify(a)}).then((v) => v ?? 'ok', (e) => 'error: ' + e)`),
    // As if someone came back to this window.
    focus: () => ev("window.__TAURI_INTERNALS__.invoke('plugin:event|emit_to', { target: { kind: 'Window', label: 'main' }, event: 'tauri://focus', payload: null })"),
    press: (text) => ev(`{ const b = [...document.querySelectorAll('[role=dialog] button')].find((b) => b.textContent === ${JSON.stringify(text)}); b?.click(); !!b }`),
    title: () => ev("document.querySelector('.gz-filetitle')?.title ?? ''"),
    // Asks the window to close, like its X.
    close: (ms = 15000) => { spawn('taskkill', ['/PID', String(child.pid)], { stdio: 'ignore' }); return Promise.race([gone.then(rest), wait(ms).then(() => 'still open')]); },
    end: () => { child.kill(); return gone.then(rest); },
  };
  // What reaches the window and which picture it shows, from the start, in case something is in the way of the test.
  const record = `if (!window.seen) { const t0 = Date.now(), add = (x) => window.seen.push((Date.now() - t0) + ' ' + x); let last = ''; window.seen = [];
    for (const t of ['keydown', 'mousedown', 'wheel', 'focus', 'blur']) window.addEventListener(t, (e) => add(t + ' ' + (e.ctrlKey ? 'ctrl ' : '') + (e.key ?? '') + ' ' + (e.clientX ?? '') + ' ' + (e.target?.className ?? '')), true);
    setInterval(() => { const now = document.querySelector('.gz-filetitle')?.title ?? ''; if (now !== last) add('shows ' + (last = now)); }, 20); } 1`;
  await send('Page.enable'); await send('Page.addScriptToEvaluateOnNewDocument', { source: record }); await ev(record);
  await until(() => ev("!!document.querySelector('.gz-stage img')"), 20000);
  // Picks and stars start switched off.
  if (!(await ev("!!document.querySelector('.app-rating')"))) {
    await ev("localStorage.setItem('gazou.prefs', JSON.stringify({ ...JSON.parse(localStorage.getItem('gazou.prefs') ?? '{}'), culling: true, advanceOnFlag: false })); location.reload()");
    await until(() => ev("!!document.querySelector('.app-rating') && !!document.querySelector('.gz-stage img')"), 20000);
  }
  await wait(600);
  return w;
}
const saved = () => { if (!fs.existsSync(file)) return {}; const all = JSON.parse(fs.readFileSync(file, 'utf8')).folders; return all[photos.toLowerCase()] ?? {}; };
const aside = () => fs.readdirSync(data).filter((f) => f.startsWith('ratings.damaged')).sort().join();
const mark = (n) => path.join(photos, `made-up-${n}.jpg`);

try {
  // ---- a damaged file, and one that 0.7.0 already kept ----
  fs.writeFileSync(file, '{"folders":{"c:'); fs.writeFileSync(path.join(data, 'ratings.damaged.json'), 'older');
  let a = await start('a');
  const told = await until(() => a.dialog());
  check('a damaged file is told, with its place', /were damaged/.test(told) && told.includes(path.join(data, 'ratings.damaged-1.json')), told);
  if (process.env.GAZOU_E2E_SHOT) fs.writeFileSync(process.env.GAZOU_E2E_SHOT, await a.shot());
  check('so is the one 0.7.0 kept', told.includes(path.join(data, 'ratings.damaged-2.json')) && /Last saved \d{4}-/.test(told), told);
  check('both are kept as they were', fs.readFileSync(path.join(data, 'ratings.damaged-1.json'), 'utf8') === '{"folders":{"c:' && fs.readFileSync(path.join(data, 'ratings.damaged-2.json'), 'utf8') === 'older', aside());
  await a.ev("document.querySelector('.app-scrim').dispatchEvent(new MouseEvent('mousedown', { bubbles: true }))"); await wait(300);
  await a.key(' ', 'Space', 32); await a.key('Enter', 'Enter', 13); await wait(300);
  check('a click beside it, Space and Enter leave it open', /were damaged/.test(await a.dialog()));
  await a.key('Escape', 'Escape', 27); await wait(300); await a.focus(); await wait(800);
  check('Esc puts it off', !(await a.dialog()), await a.dialog());
  await a.end();
  a = await start('a');
  check('but only until Gazou is opened again', /were damaged/.test(await until(() => a.dialog())));
  await a.press('OK'); await wait(300);
  check('OK closes it', !(await a.dialog()));
  await a.close();
  a = await start('a'); await wait(1500);
  check('and it is not told again', !(await a.dialog()), await a.dialog());

  // ---- two windows ----
  const b = await start('b');
  await b.press('OK'); await wait(300);
  // Both show the same picture without marks. One gives a star, the other, which doesn't know yet, a pick.
  check('both show the first picture', (await a.title()).includes('01-photo') && (await b.title()).includes('01-photo'), `${await a.title()} ${await a.ev('seen.join()')} | ${await b.title()} ${await b.ev('seen.join()')}`);
  await a.star(4); await until(() => saved()['01-photo.jpg']?.stars === 4);
  await b.key('p', 'KeyP', 80);
  await until(() => saved()['01-photo.jpg']?.flag === 1);
  check('a pick in one window keeps the stars from the other', JSON.stringify(saved()['01-photo.jpg']) === '{"flag":1,"stars":4}', JSON.stringify(saved()));
  check('and that window then shows them', (await until(async () => (await b.stars()) === 4)) === true, await b.stars());
  const burst = (w, who, n) => w.ev(`Promise.all(Array.from({ length: ${n} }, (_, i) => window.__TAURI_INTERNALS__.invoke('change_rating', { path: ${JSON.stringify(mark(who))}.replace('.jpg', '-' + i + '.jpg'), stars: i % 5 + 1 }).then(() => 0, (e) => e))).then((r) => r.filter(Boolean).join())`);
  const errors = await Promise.all([burst(a, 'a', 150), burst(b, 'b', 150)]);
  const missing = ['a', 'b'].flatMap((w) => Array.from({ length: 150 }, (_, i) => `made-up-${w}-${i}.jpg`).filter((f, i) => saved()[f]?.stars !== i % 5 + 1));
  check('300 changes from two windows at the same moment: none is lost', !missing.length && !errors.join(''), `${missing.length} lost; ${errors}`);

  // ---- a window ends in the middle of saving ----
  burst(a, 'ended', 400); const others = burst(b, 'stays', 60);
  await wait(250); await a.end();
  check('the other window saves on', (await others) === '' && Array.from({ length: 60 }, (_, i) => saved()[`made-up-stays-${i}.jpg`]?.stars).every(Boolean));
  check('nothing was damaged', aside() === 'ratings.damaged-1.json,ratings.damaged-2.json', aside());

  // Depending on the moment, the ended window left its half-written file. It's kept, and is in nobody's way.
  const half = path.join(data, 'ratings.tmp');
  if (!fs.existsSync(half)) fs.writeFileSync(half, '{"folders":{"c:');
  const left = fs.readFileSync(half, 'utf8');

  // ---- closing right after a star ----
  await b.star(2);
  check('closing waits for the last star', (await b.close()) === 0 && saved()['01-photo.jpg'].stars === 2, JSON.stringify(saved()['01-photo.jpg']));

  check('a half-written file stays as it was, and nothing else is left over', fs.readFileSync(half, 'utf8') === left && fs.readdirSync(data).filter((f) => f.endsWith('.tmp')).join() === 'ratings.tmp', fs.readdirSync(data));
  fs.rmSync(half);

  // ---- it can't be saved ----
  a = await start('a');
  const before = fs.readFileSync(file, 'utf8');
  fs.mkdirSync(half);
  await a.star(5);
  check('a star that could not be saved is told', /Couldn't save your picks and stars/.test(await until(async () => /save/.test(await a.toast()) && a.toast(), 12000)), await a.toast());
  check('and not shown as if it were', (await until(async () => (await a.stars()) === 2)) === true, await a.stars());
  check('the old file is as it was', fs.readFileSync(file, 'utf8') === before);
  for (const n of [1, 3, 4, 5, 1, 3, 4, 5]) await a.star(n);
  const asked = Date.now();
  const closing = a.close(9000), why = await until(async () => /Couldn't save/.test(await a.toast()) && a.toast(), 8000);
  check('eight of them do not wait one after the other', Date.now() - asked < 6000, Date.now() - asked);
  check('closing stays open if the last stars could not be saved', /Couldn't save your picks and stars/.test(why) && (await closing) === 'still open', why);
  // It can't even be read.
  fs.renameSync(file, file + '.away'); fs.mkdirSync(file);
  await a.star(5);
  check('unreadable: it says that the star was not saved', /Couldn't save your picks and stars, because/.test(await until(async () => /because/.test(await a.toast()) && a.toast(), 12000)), await a.toast());
  check('unreadable: the star does not stay on screen', (await until(async () => (await a.stars()) === 2, 12000)) === true, await a.stars());
  fs.rmdirSync(file); fs.renameSync(file + '.away', file); fs.rmdirSync(half);
  await a.star(4); await until(() => saved()['01-photo.jpg']?.stars === 4);
  check('after that it saves again', saved()['01-photo.jpg']?.stars === 4, JSON.stringify(saved()['01-photo.jpg']));

  // ---- unsaved edits and a filter: edits never move on to another picture ----
  const bytes = (f) => fs.readFileSync(path.join(photos, f)).toString('base64');
  const was = { 1: bytes('01-photo.jpg'), 2: bytes('02-photo.jpg'), 3: bytes('03-photo.jpg') };
  await a.call('change_rating', { path: path.join(photos, '01-photo.jpg'), flag: 1 }); await a.call('change_rating', { path: path.join(photos, '02-photo.jpg'), flag: 1 });
  await a.focus(); await wait(800);
  await a.ev("document.querySelector('[aria-label=\"Sort and filter\"]').click()"); await wait(300);
  await a.ev("[...document.querySelectorAll('.gz-menu-item')].find((b) => b.textContent.startsWith('Picks')).click()"); await wait(600);
  await a.key('h', 'KeyH', 72); await wait(400);
  // Another window takes the pick away while this one is editing.
  await a.call('change_rating', { path: path.join(photos, '01-photo.jpg'), flag: 0 }); await a.focus(); await wait(800);
  check('another window\'s change does not swap the picture being edited', (await a.title()).includes('01-photo'), await a.title());
  await a.call('change_rating', { path: path.join(photos, '01-photo.jpg'), flag: 1 });
  await a.key('p', 'KeyP', 80); await wait(400);
  check('unpicking asks about the edits first', /Save changes to 01-photo.jpg/.test(await a.dialog()), await a.dialog());
  await a.press('Cancel'); await wait(400);
  check('Cancel keeps picture, pick and edits together', (await a.title()).includes('01-photo') && saved()['01-photo.jpg'].flag === 1, await a.title());
  await a.key('p', 'KeyP', 80); await wait(400); await a.press('Save');
  await until(() => !saved()['01-photo.jpg']?.flag); await wait(800);
  check('Save writes the picture that was edited, and only that', bytes('01-photo.jpg') !== was[1] && bytes('02-photo.jpg') === was[2] && bytes('03-photo.jpg') === was[3] && !saved()['01-photo.jpg'].flag, await a.toast());
  check('then the next pick is shown', (await a.title()).includes('02-photo'), await a.title());
  // Another program is just replacing the picture that is being edited.
  await a.key('h', 'KeyH', 72); await wait(400);
  fs.renameSync(path.join(photos, '02-photo.jpg'), path.join(tmp, '02-photo.jpg')); await a.focus(); await wait(250);
  fs.renameSync(path.join(tmp, '02-photo.jpg'), path.join(photos, '02-photo.jpg')); await wait(1000);
  await a.key('p', 'KeyP', 80); await wait(400);
  check('missing for a moment: the edits are still there', /Save changes to 02-photo.jpg/.test(await a.dialog()), `${await a.title()} ${await a.toast()}`);
  await a.press('Cancel'); await wait(300);
  // It goes away for good with a save question still on screen.
  await a.key('p', 'KeyP', 80); await wait(400);
  check('the question belongs to the second picture', /Save changes to 02-photo.jpg/.test(await a.dialog()), await a.dialog());
  fs.renameSync(path.join(photos, '02-photo.jpg'), path.join(tmp, '02-photo.jpg')); await a.focus(); await wait(1200);
  check('Save for a missing picture cannot target the next pick', !/Save changes to/.test(await a.dialog()), await a.dialog());
  check('edits of a picture that is gone are not left on its neighbour', /isn't in this folder any more/.test(await a.toast()), await a.toast());
  await a.key('s', 'KeyS', 83, true); await wait(800);
  check('so nothing else is overwritten', bytes('03-photo.jpg') === was[3] && !fs.existsSync(path.join(photos, '02-photo.jpg')));
  // The edited picture is still in memory: it can be saved as a copy. The Save dialog is filled in by save-dialog.ps1.
  check('the edited picture can still be saved as a copy', /Save a copy/.test(await a.toast()), await a.toast());
  // GitHub's runner can't drive a real Save dialog, so this check runs only on a desktop (not when CI is set).
  if (process.env.CI) console.log('SKIP Save a copy writes the edited picture where it was asked to - needs a real Save dialog, so it runs only on a desktop, not on GitHub');
  else {
    const copy = path.join(tmp, '02-rescued.png');
    await a.ev("[...document.querySelectorAll('.app-toast button')].find((b) => b.textContent === 'Save a copy')?.click(); 1");
    execFileSync('powershell', ['-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', path.join(path.dirname(fileURLToPath(import.meta.url)), 'save-dialog.ps1'), String(a.child.pid), copy], { stdio: 'ignore', timeout: 30000 });
    const said = []; // every message, also one that is gone again
    await until(async () => { const t = await a.toast(); if (t && t !== said.at(-1)) said.push(t); return fs.existsSync(copy); }, 8000); await wait(500);
    check('Save a copy writes the edited picture where it was asked to', fs.existsSync(copy) && fs.readFileSync(copy).subarray(1, 4).toString() === 'PNG' && /Saved 02-rescued.png/.test(await a.toast()) && bytes('03-photo.jpg') === was[3], `said: ${said.join(' | ')}; there: ${fs.readdirSync(tmp)} / ${fs.readdirSync(photos)}`);
  }
  fs.renameSync(path.join(tmp, '02-photo.jpg'), path.join(photos, '02-photo.jpg'));
  await a.close();
  a = await start('a');

  // ---- damaged while Gazou is open ----
  fs.writeFileSync(file, '\0'.repeat(500));
  await a.star(3);
  check('damage found while saving is told too', (await until(() => a.dialog())).includes('ratings.damaged-3.json'), await a.dialog());
  check('a new file was begun, with the new star', JSON.stringify(saved()) === '{"01-photo.jpg":{"flag":0,"stars":3}}', `${JSON.stringify(saved())} ${await a.title()} ${await a.ev('seen.join()')}`);
  check('and every damaged one is kept', aside() === 'ratings.damaged-1.json,ratings.damaged-2.json,ratings.damaged-3.json', aside());
  await a.key('Escape', 'Escape', 27); await wait(300);
  check('Esc closes it', !(await a.dialog()));
  await a.close();

  // ---- the disk is full ----
  if (process.env.GAZOU_E2E_SMALL_DRIVE) {
    data = path.join(process.env.GAZOU_E2E_SMALL_DRIVE, 'data'); file = path.join(data, 'ratings.json');
    fs.mkdirSync(data);
    const many = Object.fromEntries(Array.from({ length: 5000 }, (_, i) => [`made-up-${i}.jpg`, { flag: 1, stars: 2 }]));
    fs.writeFileSync(file, JSON.stringify({ folders: { [photos.toLowerCase()]: many } }));
    a = await start('full');
    const fill = path.join(process.env.GAZOU_E2E_SMALL_DRIVE, 'fill'), f = fs.openSync(fill, 'w');
    for (const size of [1 << 20, 4096]) try { for (;;) fs.writeSync(f, Buffer.alloc(size, 1)); } catch { /* full */ }
    fs.closeSync(f);
    const whole = fs.readFileSync(file, 'utf8');
    await a.star(4);
    check('full disk: it is told', /Couldn't save your picks and stars/.test(await until(async () => /save/.test(await a.toast()) && a.toast(), 12000)), await a.toast());
    check('full disk: the star is not shown as saved', (await until(async () => (await a.stars()) === 0)) === true, await a.stars());
    check('full disk: nothing is lost and nothing left over', fs.readFileSync(file, 'utf8') === whole && !fs.existsSync(path.join(data, 'ratings.tmp')), fs.readdirSync(data));
    fs.rmSync(fill);
    await a.star(5);
    check('with room again it saves', (await until(() => saved()['01-photo.jpg']?.stars === 5)) === true && Object.keys(saved()).length === 5001);
    await a.close();
  }
} catch (e) {
  check('run', false, e.stack);
} finally {
  for (const c of open) c.kill();
}
console.log(`${passed} passed, ${failed} failed`);
process.exit(failed ? 1 : 0);
