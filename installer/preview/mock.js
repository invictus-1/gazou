// Fake Tauri backend for previewing the setup UI in a browser.
const qs = new URLSearchParams(location.search);
const handlers = [];
window.__MOCK = { mode: qs.get('mode') || 'install', fail: qs.get('fail') };
window.__TAURI__ = {
  core: { invoke: async (cmd, args) => {
    if (cmd === 'info') return { mode: __MOCK.mode, version: qs.get('v') || '0.1.0', dir: String.raw`C:\Users\you\AppData\Local\Programs\Gazou`, installed: qs.get('installed'), size_mb: 9.8, desktop_link: true };
    if (cmd === 'install' || cmd === 'uninstall') {
      for (let s = 0; s <= 4; s++) { await new Promise(r => setTimeout(r, 150)); if (__MOCK.fail && s === 1) throw __MOCK.fail; handlers.forEach(h => h({ payload: { step: s, pct: 1 } })); }
      return null;
    }
    console.log('invoke', cmd, args); return null;
  } },
  event: { listen: async (n, h) => { handlers.push(h); return () => handlers.splice(handlers.indexOf(h), 1); } },
  window: { getCurrentWindow: () => ({ show: async () => {}, minimize: async () => {} }) },
};
