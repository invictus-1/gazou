// Gazou Setup front end. Plain JS: the Tauri API comes from window.__TAURI__.
const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const win = window.__TAURI__.window.getCurrentWindow();

const $ = (id) => document.getElementById(id);

/* ---------- the language: main.rs gives its texts (src-tauri/lang), the English one is the key ---------- */
const { lang, table } = window.__words ?? { lang: 'en', table: {} };
const t = (key, values = {}) => (table[key] ?? key).split('||')[0].replace(/\{(\w+)\}/g, (all, k) => (k in values ? String(values[k]) : all));
const mb = () => t('{size} MB', { size: info.size_mb.toLocaleString(lang, { minimumFractionDigits: 1, maximumFractionDigits: 1 }) });
document.documentElement.lang = lang === 'zh' ? 'zh-Hans' : lang;
document.title = t('Gazou Setup');
{
  const texts = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  while (texts.nextNode()) {
    const said = texts.currentNode.data.trim().replace(/\s+/g, ' ');
    if (said in table) texts.currentNode.data = table[said];
  }
  document.querySelectorAll('[aria-label]').forEach((e) => e.setAttribute('aria-label', t(e.getAttribute('aria-label'))));
}
const art = $('art');
const reduced = matchMedia('(prefers-reduced-motion: reduce)').matches;

const INSTALL_STEPS = [
  { label: t('Copying Gazou'), until: 1, ms: 1300, detail: () => mb() },
  { label: t('Registering image types'), until: 2, ms: 900, detail: () => t('24 types') },
  { label: t('Adding shortcuts'), until: 3, ms: 700 },
  { label: t('Finishing up'), until: 4, ms: 600 },
];
const UNINSTALL_STEPS = [
  { label: t('Checking Gazou is closed'), until: 0, ms: 600 },
  { label: t('Removing shortcuts'), until: 1, ms: 700 },
  { label: t('Unregistering image types'), until: 2, ms: 800 },
  { label: t('Removing files'), until: 4, ms: 900 },
];

let info = null;
let current = null;
let busy = false;

/* ---------- screens ---------- */
function show(id) {
  const next = $(id);
  if (current === next) return;
  if (current) {
    const prev = current;
    prev.classList.remove('on');
    prev.classList.add('off');
    setTimeout(() => prev.classList.remove('off'), 280);
  }
  next.style.setProperty('--base', current ? '220ms' : '700ms');
  next.classList.add('on');
  current = next;
  const first = next.querySelector('.btn-primary:not([disabled])');
  if (first) setTimeout(() => first.focus({ preventScroll: true }), 300);
}

/* ---------- art ---------- */
function setArt(state) { art.dataset.state = state; }

function seedDrift() {
  const box = $('drift');
  const kinds = ['', '', '', 'a', 'w'];
  for (let n = 0; n < 16; n++) {
    const i = document.createElement('i');
    const k = kinds[n % kinds.length];
    if (k) i.className = k;
    const w = 14 + Math.random() * 30;
    i.style.cssText = `left:${Math.random() * 100}%;width:${w}px;height:${w * 0.72}px;` +
      `--d:${9 + Math.random() * 9}s;--delay:${-Math.random() * 16}s;--o:${(0.05 + Math.random() * 0.12).toFixed(2)};` +
      `--r0:${Math.random() * 40 - 20}deg;--r1:${Math.random() * 120 - 60}deg`;
    box.appendChild(i);
  }
}

function burst() {
  if (reduced) return;
  const b = $('burst');
  b.innerHTML = '';
  const colors = ['var(--accent)', '#ffbb70', '#fff4ab', '#fff3d9', '#ff712c']; // the icon's colours
  for (let n = 0; n < 34; n++) {
    const i = document.createElement('i');
    const a = (n / 34) * Math.PI * 2 + Math.random() * 0.3;
    const d = 90 + Math.random() * 120;
    const w = 6 + Math.random() * 12;
    i.style.cssText = `width:${w}px;height:${w * 0.72}px;background:${colors[n % colors.length]};` +
      `--x:${Math.cos(a) * d}px;--y:${Math.sin(a) * d - 20}px;--r:${Math.random() * 540 - 270}deg;` +
      `animation-delay:${Math.random() * 90}ms;animation-duration:${1100 + Math.random() * 600}ms`;
    b.appendChild(i);
  }
  setTimeout(() => { b.innerHTML = ''; }, 2000);
}

function splitWordmark() {
  const w = $('wordmark');
  w.innerHTML = [...w.textContent].map((c, i) => `<span style="--i:${i}">${c}</span>`).join('');
}

/* ---------- progress ---------- */
function buildSteps(steps) {
  const ol = $('steps');
  ol.innerHTML = '';
  steps.forEach((s, n) => {
    const li = document.createElement('li');
    li.className = 'step st';
    li.style.setProperty('--i', String(n + 2));
    li.innerHTML = `<span class="ind"><span class="spin"></span><svg class="ok" viewBox="0 0 20 20"><circle cx="10" cy="10" r="10"/><path d="M5.5 10.5l3 3 6-6.5"/></svg></span>` +
      `<span>${s.label}</span><span class="step-detail">${s.detail ? s.detail() : ''}</span>`;
    ol.appendChild(li);
  });
  return [...ol.children];
}

function setMeter(f) {
  const pct = Math.round(Math.max(0, Math.min(1, f)) * 100);
  $('meterFill').style.width = pct + '%';
  $('meterPct').textContent = pct + '%';
}

const easeInOut = (t) => (t < 0.5 ? 2 * t * t : 1 - Math.pow(-2 * t + 2, 2) / 2);

/**
 * Runs the real work and a paced timeline side by side: each step stays on screen for at least
 * its `ms` (so the work is readable) and never finishes before the backend reports it done.
 * Returns the error string, or null on success.
 */
async function runSteps(steps, job) {
  const rows = buildSteps(steps);
  let done = -1;
  let failed = null;
  const unlisten = await listen('progress', (e) => {
    if (e.payload.pct >= 1) done = Math.max(done, e.payload.step);
  });
  const work = job().then(() => { done = 99; }, (err) => { failed = String(err); });
  const total = steps.length;
  for (let i = 0; i < total; i++) {
    rows[i].classList.add('active');
    const start = performance.now();
    const ms = reduced ? 1 : steps[i].ms;
    await new Promise((resolve) => {
      const tick = () => {
        if (failed) return resolve();
        const t = Math.min(1, (performance.now() - start) / ms);
        const ready = done >= steps[i].until;
        // Ease toward the end of the step; hold at 92% of it until the backend catches up.
        setMeter((i + easeInOut(t) * (ready ? 1 : 0.92)) / total);
        if (t >= 1 && ready) resolve();
        else requestAnimationFrame(tick);
      };
      tick();
    });
    rows[i].classList.remove('active');
    if (failed) { rows[i].classList.add('failed'); break; }
    rows[i].classList.add('done');
  }
  await work;
  unlisten();
  return failed;
}

/* ---------- flows ---------- */
async function doInstall() {
  if (busy) return;
  busy = true;
  $('btnClose').disabled = true;
  $('progEyebrow').textContent = info.installed ? t('Updating') : t('Installing');
  $('progTitle').textContent = t('Setting things up…');
  setMeter(0);
  show('s-progress');
  setArt('working');
  await wait(450);
  const err = await runSteps(INSTALL_STEPS, () => invoke('install', { opts: { desktop: $('optDesktop').checked, wait: info.mode === 'update' } }));
  busy = false;
  $('btnClose').disabled = false;
  if (err) return fail(err, doInstall);
  $('progTitle').textContent = t('All done');
  await wait(350);
  setArt('done');
  burst();
  if (info.mode === 'update') {
    // Started from Gazou's "Install update": say so briefly, then reopen Gazou.
    $('doneTitle').textContent = t('Updated to {version}', { version: info.version });
    $('doneLead').textContent = t('Reopening Gazou…');
    $('doneStack').hidden = true;
    $('defaultHint').hidden = true;
    show('s-done');
    await wait(1800);
    try { await invoke('launch'); } catch { /* the Start menu still works */ }
    quit();
    return;
  }
  show('s-done');
}

async function doUninstall() {
  if (busy) return;
  busy = true;
  $('btnClose').disabled = true;
  $('progEyebrow').textContent = t('Uninstalling');
  $('progTitle').textContent = t('Removing Gazou…');
  setMeter(0);
  show('s-progress');
  setArt('working');
  await wait(450);
  let left = '';
  const err = await runSteps(UNINSTALL_STEPS, () => invoke('uninstall', { opts: { purge: $('optPurge').checked } }).then((l) => { left = l; }));
  busy = false;
  $('btnClose').disabled = false;
  if (err) return fail(err, doUninstall);
  await wait(300);
  if (left) $('removedLead').textContent = t('Your images are exactly where they were. {left}', { left });
  setArt('removed');
  show('s-removed');
}

let retry = null;
function fail(err, again) {
  setArt('idle');
  retry = again;
  if (err === 'in_use') {
    $('errTitle').textContent = t('Gazou is open');
    $('errText').textContent = t('Close every Gazou window, then try again.');
  } else {
    $('errTitle').textContent = t('Something went wrong');
    $('errText').textContent = err;
  }
  show('s-error');
}

const wait = (ms) => new Promise((r) => setTimeout(r, reduced ? 0 : ms));
const quit = () => invoke('quit');

/* ---------- wiring ---------- */
$('btnMin').addEventListener('click', () => win.minimize());
$('btnClose').addEventListener('click', () => { if (!busy) quit(); });
document.querySelectorAll('[data-act="cancel"], [data-act="close"]').forEach((b) => b.addEventListener('click', quit));
$('btnInstall').addEventListener('click', doInstall);
$('btnRemove').addEventListener('click', doUninstall);
$('btnRetry').addEventListener('click', () => retry && retry());
$('btnLaunch').addEventListener('click', async () => {
  try { await invoke('launch'); quit(); } catch (e) { fail(String(e), null); }
});
$('btnDefault').addEventListener('click', async () => {
  await invoke('open_default_apps').catch(() => {});
  const hint = t("In Settings, click each file type (.jpg, .png…) and choose **Gazou**. If there's a **Set default** button at the top, that does them all at once.");
  $('defaultHint').replaceChildren(...hint.split('**').map((part, i) => (i % 2 ? Object.assign(document.createElement('b'), { textContent: part }) : part)));
});
document.addEventListener('keydown', (e) => {
  if (e.key === 'Escape' && !busy) quit();
});
document.addEventListener('contextmenu', (e) => e.preventDefault());

async function start() {
  info = await invoke('info');
  splitWordmark();
  seedDrift();
  $('artVer').textContent = 'v' + info.version;
  $('whereText').textContent = info.dir;
  $('sizeNote').textContent = t('{size} · no admin needed||size: 14.2 MB', { size: mb() });
  if (info.mode === 'uninstall') {
    $('barTitle').textContent = t('Uninstall Gazou');
    show('s-confirm');
  } else if (info.mode === 'update') {
    $('barTitle').textContent = t('Updating Gazou');
    $('optDesktop').checked = info.desktop_link;
  } else {
    if (info.installed) {
      const same = info.installed === info.version;
      $('welcomeLead').textContent = same
        ? t('Gazou {version} is already installed. Install it again to repair it.', { version: info.installed })
        : t('Gazou {old} is installed. This updates it to {version}; your settings stay.', { old: info.installed, version: info.version });
      $('btnInstallText').textContent = same ? t('Reinstall') : t('Update');
    }
    show('s-welcome');
  }
  await document.fonts.ready;
  await win.show();
  // Start the intro once the window is on screen.
  requestAnimationFrame(() => requestAnimationFrame(() => document.body.classList.add('go')));
  setTimeout(() => { if (art.dataset.state === 'intro') setArt('idle'); }, 2600);
  if (info.mode === 'update') setTimeout(doInstall, reduced ? 0 : 900);
}
start();
