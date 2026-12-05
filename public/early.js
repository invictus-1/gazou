// Runs before the app's own code has loaded (a plain script, so it isn't deferred like the
// bundle): asks Gazou which image it was opened with, lists its folder and starts fetching and
// decoding that image straight away. The app picks up the same folder listing and image, so a
// double-clicked photo is on screen about 100 ms sooner.
(function () {
  var core = window.__TAURI_INTERNALS__;
  if (!core) return;
  var viewable = /\.(jpe?g|jfif|jpe|png|gif|webp|avif|bmp|ico|svg)$/i;
  var early = { image: null };
  // The folder order the user chose (src/prefs.ts), so the listing matches the app's.
  var sort;
  try {
    var prefs = JSON.parse(localStorage.getItem('gazou.prefs') || '{}');
    sort = { by: prefs.sortBy || 'windows', desc: !!prefs.sortDesc };
  } catch (e) {
    sort = { by: 'windows', desc: false };
  }
  early.folder = core.invoke('launch_path').then(function (p) {
    return p ? core.invoke('list_folder', { path: p, sort: sort }) : null;
  });
  early.folder.then(function (f) {
    var e = f && f.files[f.index];
    if (!e || !viewable.test(e.path)) return;
    var im = new Image();
    im.decoding = 'async';
    im.crossOrigin = 'anonymous';
    // The same URL the app builds (fileUrl in src/api.ts).
    im.src = (f.base ? f.base + encodeURIComponent(e.name) : core.convertFileSrc(e.path)) + '?v=' + e.modified;
    im.decode().catch(function () {});
    early.image = im; // held so the decoded pixels stay in memory until the app shows them
  }, function () {});
  window.__gazouEarly = early;
})();
