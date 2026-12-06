// Runs before the app's own code has loaded (a plain script, so it isn't deferred like the
// bundle): asks Gazou which image it was opened with and starts fetching and decoding it straight
// away, while the whole folder is listed alongside. The listing can take a while (in File
// Explorer's order it waits on Explorer, which may be busy making thumbnails), so the photo
// doesn't wait for it. The app picks up the same image, entry and listing.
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
  early.entry = core.invoke('launch_entry');
  early.folder = core.invoke('launch_path').then(function (p) {
    return p ? core.invoke('list_folder', { path: p, sort: sort }) : null;
  });
  early.entry.then(function (f) {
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
