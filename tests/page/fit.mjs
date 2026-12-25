// Does everything fit in every language? Opens Gazou's page (look.mjs) in an Edge without a window, goes through its
// pages and dialogs, and says what is cut off, on two lines or outside:
//   node tests/page/fit.mjs [--long] [--theme gold] [--langs de,ru,ja] [--pictures folder] [--size 1100x760]
//     [--window [--pages edit,saving] | --setup]
// --long makes each translation 40 % longer first. Made-up pictures only; needs Edge, so it isn't part of the fast tests.
import { spawn } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';

const args = process.argv.slice(2), arg = (n, or) => { const i = args.indexOf(`--${n}`); return i < 0 ? or : args[i + 1]; };
const langs = arg('langs', 'en,de,es,ru,zh,ja,ko').split(','), theme = arg('theme', 'dark'), folder = arg('pictures', ''), pages = arg('pages', ''), [W, H] = arg('size', '1100x760').split('x').map(Number);
if (args.includes('--long')) process.env.LONG = '1';
setTimeout(() => { console.log('took longer than 9 minutes'); process.exit(2); }, 540000).unref();

const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'gazou-fit-')), port = 9850 + Math.floor(Math.random() * 100);
const { longer } = await import('./look.mjs');
const edge = spawn('C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe', ['--headless=new', `--remote-debugging-port=${port}`, `--user-data-dir=${tmp}`, '--no-first-run', '--mute-audio', `--window-size=${W},${H}`, 'about:blank'], { stdio: 'ignore' });
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
let ws, wrong = 0;
try {
  let page;
  for (let i = 0; i < 200 && !page; i++) { try { page = (await (await fetch(`http://127.0.0.1:${port}/json`)).json()).find((t) => t.type === 'page'); } catch { /* not up yet */ } await wait(100); }
  ws = new WebSocket(page.webSocketDebuggerUrl);
  await new Promise((r, j) => { ws.onopen = r; ws.onerror = j; });
  let id = 0; const pending = new Map();
  ws.onmessage = (m) => { const d = JSON.parse(m.data); pending.get(d.id)?.(d); pending.delete(d.id); };
  const send = (method, params = {}) => new Promise((r) => { pending.set(++id, r); ws.send(JSON.stringify({ id, method, params })); });
  const ev = async (e) => { const r = (await send('Runtime.evaluate', { expression: e, returnByValue: true, awaitPromise: true })).result; if (r?.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description); return r?.result?.value; };
  await send('Emulation.setDeviceMetricsOverride', { width: W, height: H, deviceScaleFactor: 1, mobile: false });
  const key = (k, o = {}) => ev(`window.dispatchEvent(new KeyboardEvent('keydown', { key: ${JSON.stringify(k)}, bubbles: true, cancelable: true, ...${JSON.stringify(o)} })); 1`);
  const until = async (what) => { for (let i = 0; i < 100; i++) { if (await ev(`!!(${what})`)) return; await wait(50); } throw new Error(`never came: ${what}`); };
  const there = (s) => until(`document.querySelector(${JSON.stringify(s)})`);

  const PAGES = {
    welcome: ['&welcome', () => there('.gz-empty')],
    viewer: ['', () => there('.app-img')],
    culling: ['&culling', () => there('.app-img')],
    menu: ['', async () => { await there('.app-img'); await ev("document.querySelector('.app-stage').lastElementChild; [...document.querySelectorAll('.app-stage, .app-stage *')].forEach(() => 0); document.querySelector('.app-img').dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true, clientX: 900, clientY: 500 })); 1"); await there('.gz-menu'); }],
    more: ['', async () => { await there('.app-img'); await ev("[...document.querySelectorAll('.app-topbar .gz-iconbtn')].pop().click(); 1"); await there('.gz-menu'); }],
    edit: ['', async () => { await there('.app-img'); await key('e'); await there('.gz-panel'); }],
    saving: ['', async (lang) => { await there('.app-img'); await key('e'); await there('.gz-panel-foot'); const said = lang === 'en' ? {} : JSON.parse(fs.readFileSync(path.join(import.meta.dirname, '../../src/lang', `${lang}.json`), 'utf8')); await ev(`[...document.querySelectorAll('.gz-panel-foot button')].pop().textContent = ${JSON.stringify(said['Saving…'] ?? 'Saving…')}; 1`); }],
    info: ['', async () => { await there('.app-img'); await key('i'); await there('.gz-panel'); }],
    crop: ['', async () => { await there('.app-img'); await key('c'); await wait(300); }],
    marks: ['', async () => { await there('.app-img'); await key('m'); await there('.app-markbar'); }],
    compare: ['', async () => { await there('.app-img'); await key('s'); await there('.app-compare'); }],
    export: ['', async () => { await there('.app-img'); await key('e', { ctrlKey: true }); await there('.app-export'); }],
    remove: ['', async () => { await there('.app-img'); await key('Delete', { shiftKey: true }); await there('.app-dialog'); }],
    shortcuts: ['', async () => { await there('.app-img'); await key('?'); await there('.app-keys'); }],
    settings: ['&settings', () => there('.app-settings')],
    settings2: ['&settings', async () => { await there('.app-settings'); await ev("(() => { const b = document.querySelector('.app-dialog-body'); b.scrollTop = b.scrollHeight / 3; })(); 1"); }],
    settings3: ['&settings', async () => { await there('.app-settings'); await ev("(() => { const b = document.querySelector('.app-dialog-body'); b.scrollTop = b.scrollHeight; })(); 1"); }],
    problems: ['&settings', async () => { await there('.app-settings'); await ev("[...document.querySelectorAll('.app-set-row')].pop().querySelector('.gz-btn').click(); 1"); await there('.app-problems'); }],
  };

  // Runs in the page: every text that is cut off, every button on two lines, everything outside the window.
  const look = () => {
    const out = [], seen = (e) => { const c = getComputedStyle(e); return c.visibility !== 'hidden' && c.display !== 'none' && +c.opacity > 0; };
    const name = (e) => `${e.className?.baseVal ?? e.className ?? e.tagName} "${(e.textContent || '').trim().slice(0, 50)}"`;
    for (const e of document.querySelectorAll('#root *')) {
      if (!e.childNodes.length || !seen(e) || e.closest('svg')) continue;
      const own = [...e.childNodes].filter((n) => n.nodeType === 3 && n.data.trim());
      const r = e.getBoundingClientRect(); if (!r.width) continue;
      const style = getComputedStyle(e);
      if (own.length && e.closest('button, .gz-seg, .gz-slider-label, .gz-menu-item, .gz-kbd')) {
        const g = document.createRange(); g.selectNodeContents(own[0]);
        if (new Set([...g.getClientRects()].map((x) => Math.round(x.top))).size > 1) out.push(`two lines: ${name(e)}`);
      }
      if (e.matches('button, .gz-seg, .gz-panel-head, .gz-panel-foot, .app-dialog, .gz-panel-body, .app-dialog-body, .gz-menu, .app-dialog-actions, .gz-section-row, .app-export-row, .app-theme') && e.scrollWidth > e.clientWidth + 1 && !e.classList.contains('gz-iconbtn')) out.push(`wider than its place by ${e.scrollWidth - e.clientWidth}: ${name(e)}`);
      if (own.length && style.textOverflow === 'ellipsis' && e.scrollWidth > e.clientWidth && !e.matches('.gz-filetitle-name, .app-compare-name, .app-set-folder-path')) out.push(`cut off: ${name(e)}`);
      if (own.length) {
        const g = document.createRange(); g.selectNodeContents(e); const t = g.getBoundingClientRect(), scroll = e.closest('.app-dialog-body, .gz-panel-body, .gz-film, .app-topbar, .gz-menu');
        if (t.right > innerWidth + 1 || t.left < -1 || (!scroll && t.bottom > innerHeight + 1)) out.push(`outside the window: ${name(e)}`);
        const box = e.closest('.app-dialog, .gz-panel, .app-theme, .gz-menu, .gz-toolbar')?.getBoundingClientRect();
        if (box && !e.closest('.gz-tip') && (t.right > box.right + 1 || t.left < box.left - 1)) out.push(`sticks out of its box: ${name(e)}`);
      }
    }
    // The buttons under a panel share one row.
    for (const foot of document.querySelectorAll('.gz-panel-foot')) if (new Set([...foot.querySelectorAll('button')].map((b) => Math.round(b.getBoundingClientRect().top))).size > 1) out.push(`buttons on two rows (${[...foot.querySelectorAll('button')].map((b) => Math.round(b.getBoundingClientRect().width)).join(' + ')} in ${foot.clientWidth}): ${name(foot)}`);
    // Two texts on top of each other, in the same row of a dialog, panel or bar.
    for (const row of document.querySelectorAll('.app-dialog *, .gz-panel *, .gz-toolbar')) {
      const kids = [...row.children].filter((k) => seen(k) && getComputedStyle(k).position !== 'absolute').map((k) => [k, k.getBoundingClientRect()]).filter(([, r]) => r.width && r.height);
      if (row.closest('svg') || row.matches('.app-set-note, p')) continue;
      for (let i = 1; i < kids.length; i++) { const [a, x] = kids[i - 1], [b, y] = kids[i]; if (x.right > y.left + 1 && y.right > x.left + 1 && x.bottom > y.top + 1 && y.bottom > x.top + 1) out.push(`on top of each other: ${name(a)} and ${name(b)}`); }
    }
    return [...new Set(out)];
  };
  // Tooltips: each button's own, which must stay in the window.
  const tips = () => [...document.querySelectorAll('.gz-tip')].map((t) => { t.style.display = 'inline-flex'; const r = t.getBoundingClientRect(), s = t.textContent; t.style.display = ''; return r.width && (r.left < 0 || r.right > innerWidth || r.bottom > innerHeight || r.top < 0) ? `tooltip outside the window (${Math.round(r.left)} to ${Math.round(r.right)}): ${s}` : null; }).filter(Boolean);

  if (!args.includes('--setup')) for (const lang of langs) for (const [what, [ask, go]] of Object.entries(PAGES).filter(([p]) => !pages || pages.split(',').includes(p))) {
    await send('Page.navigate', { url: `http://localhost:4181/?theme=${theme}&lang=${lang}${ask}` });
    await until(`location.search.includes('lang=${lang}') && document.readyState === 'complete' && document.querySelector('#root')?.firstElementChild`);
    try { await go(lang); } catch (e) { console.log(`${lang} ${what}: ${e.message}`); wrong++; continue; }
    await ev('document.fonts.ready.then(() => 1)'); await wait(250);
    if (await ev('document.documentElement.lang') !== (lang === 'zh' ? 'zh-Hans' : lang)) { console.log(`${lang} ${what}: the page is in another language`); wrong++; }
    for (const f of [...await ev(`(${look})()`), ...await ev(`(${tips})()`)]) { console.log(`${lang} ${what}: ${f}`); wrong++; }
    if (folder) fs.writeFileSync(path.join(folder, `gazou ${lang} ${what}.png`), Buffer.from((await send('Page.captureScreenshot', { format: 'png' })).result.data, 'base64'));
  }
  // The setup and uninstaller, in their own window's size. What the real one would do is only told here.
  const root = path.join(import.meta.dirname, '../..'), LEFT = "Everything else was removed, but {first} couldn't be deleted. You can delete the folder {folder} yourself, as administrator if Windows refuses.";
  const SETUP = {
    welcome: [{ mode: 'install' }, 's-welcome'], again: [{ mode: 'install', installed: '0.8.3' }, 's-welcome'], remove: [{ mode: 'uninstall', installed: '0.8.4' }, 's-confirm'],
    progress: [{ mode: 'install', hang: true }, 's-progress', 'btnInstall'], ready: [{ mode: 'install' }, 's-done', 'btnInstall'], hint: [{ mode: 'install' }, 's-done', 'btnInstall', 'btnDefault'],
    removed: [{ mode: 'uninstall', left: true }, 's-removed', 'btnRemove'], open: [{ mode: 'install', fails: true }, 's-error', 'btnInstall'],
  };
  await send('Emulation.setDeviceMetricsOverride', { width: 760, height: 480, deviceScaleFactor: 1, mobile: false });
  await send('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-reduced-motion', value: 'reduce' }] });
  await send('Page.enable');
  if (!args.includes('--window')) for (const lang of langs) {
    const file = path.join(root, 'installer/src-tauri/lang', `${lang}.json`), text = fs.existsSync(file) ? fs.readFileSync(file, 'utf8') : '{}', table = JSON.parse(args.includes('--long') ? longer(text) : text);
    for (const [what, [how, screen, ...clicks]] of Object.entries(SETUP)) {
      const left = (table[LEFT] ?? LEFT).replace('{first}', 'C:\\Users\\Somebody\\AppData\\Local\\app.gazou.viewer\\EBWebView\\a.dll').replace('{folder}', 'C:\\Users\\Somebody\\AppData\\Local\\app.gazou.viewer');
      const stand = `window.__words = ${JSON.stringify({ lang, table })}; window.__TAURI__ = { event: { listen: async () => () => {} }, window: { getCurrentWindow: () => ({ show: async () => {}, minimize() {} }) }, core: { invoke: async (name) => {
        const how = ${JSON.stringify(how)};
        if (name === 'info') return { version: '0.8.4', dir: 'C:\\\\Users\\\\Somebody\\\\AppData\\\\Local\\\\Programs\\\\Gazou', installed: null, size_mb: 14.2, desktop_link: true, ...how };
        if (name === 'install' && how.hang) return new Promise(() => {});
        if (name === 'install' && how.fails) throw 'in_use';
        return name === 'uninstall' && how.left ? ${JSON.stringify(left)} : '';
      } } };`;
      const { result } = await send('Page.addScriptToEvaluateOnNewDocument', { source: stand });
      await send('Page.navigate', { url: `http://localhost:4181/installer/ui/index.html?${lang}-${what}` });
      try {
        await until(`location.search === '?${lang}-${what}' && document.body?.classList.contains('go')`);
        for (const id of clicks) { await until(`document.getElementById('${id}').closest('.screen').classList.contains('on')`); await ev(`document.getElementById('${id}').click(); 1`); }
        await until(`document.getElementById('${screen}').classList.contains('on')`);
        await wait(1700);
        const cut = () => {
          const out = [], on = document.querySelector('.screen.on'), box = on.getBoundingClientRect(), name = (e) => `"${e.textContent.trim().replace(/\s+/g, ' ').slice(0, 60)}"`;
          if (on.scrollHeight > on.clientHeight + 1) out.push(`too tall by ${on.scrollHeight - on.clientHeight}`);
          for (const e of on.querySelectorAll('*')) {
            if (e.closest('svg') || ![...e.childNodes].some((n) => n.nodeType === 3 && n.data.trim())) continue;
            const g = document.createRange(); g.selectNodeContents(e); const r = g.getBoundingClientRect(), own = [...e.childNodes].filter((n) => n.nodeType === 3 && n.data.trim()), lines = Math.max(...own.map((n) => { const t = document.createRange(); t.selectNodeContents(n); return new Set([...t.getClientRects()].map((x) => Math.round(x.top))).size; }));
            if (r.width && (r.right > box.right - 40 || r.bottom > box.bottom - 20)) out.push(`outside its place: ${name(e)}`);
            if (lines > 1 && e.closest('.btn, .step, .check:not(.check-long)')) out.push(`two lines: ${name(e)}`);
          }
          const kids = [...on.children].map((k) => [k, k.getBoundingClientRect()]).filter(([, r]) => r.height);
          for (let i = 1; i < kids.length; i++) if (kids[i - 1][1].bottom > kids[i][1].top + 1) out.push(`on top of each other: ${name(kids[i - 1][0])} and ${name(kids[i][0])}`);
          return out;
        };
        for (const f of await ev(`(${cut})()`)) { console.log(`${lang} setup ${what}: ${f}`); wrong++; }
      } catch (e) { console.log(`${lang} setup ${what}: ${e.message}`); wrong++; }
      if (folder) fs.writeFileSync(path.join(folder, `gazou ${lang} setup ${what}.png`), Buffer.from((await send('Page.captureScreenshot', { format: 'png' })).result.data, 'base64'));
      await send('Page.removeScriptToEvaluateOnNewDocument', { identifier: result.identifier });
    }
  }
  await send('Browser.close');
} finally { ws?.close(); edge.kill(); }
console.log(wrong ? `${wrong} things don't fit` : 'everything fits');
process.exit(wrong ? 1 : 0);
