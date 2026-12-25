![Gazou](docs/banner.svg)

<div align="center">

<img src="src-tauri/icons/128x128@2x.png" width="112" alt="Gazou icon" />

# Gazou

**A fast, free image viewer for Windows. The Windows Photo Viewer replacement you've been missing.**

Double-click a photo and it's there, fitted to the window. Press → and the next one is already loaded.<br/>
No ads, no account, no cloud, no waiting.

[Install Gazou](#install) · [Build from source](#for-developers)

[![Download for Windows](https://img.shields.io/github/v/release/invictus-1/gazou?label=Download%20for%20Windows&style=for-the-badge&color=ff8a3d)](https://github.com/invictus-1/gazou/releases/latest)

**Want the whole suite?** [Get Seikatsu](https://github.com/invictus-1/Seikatsu/releases/latest): one installer for every app, and it keeps them up to date.

![Windows 10 and 11](https://img.shields.io/badge/Windows-10%20%7C%2011-0c0d0f?style=flat-square)
![Installer about 20 MB](https://img.shields.io/badge/installer-~20%20MB-0c0d0f?style=flat-square)
![No admin needed](https://img.shields.io/badge/no%20admin-needed-0c0d0f?style=flat-square)
[![GPLv3](https://img.shields.io/badge/license-GPLv3-0c0d0f?style=flat-square)](LICENSE)

<img src="docs/screenshots/viewer.jpg" alt="Gazou showing a landscape photo, with the folder's other images in a filmstrip along the bottom" width="900" />

</div>

## Why Gazou

- ⚡ **Instant.** Built in Rust, with images read straight from disk by the display engine. A double-clicked photo is on screen in about a fifth of a second, and the images either side are decoded ahead, so ← → never waits.
- 🖼️ **Every image fits.** Big or small, each photo is fitted to the window. Double-click for 100%, scroll to zoom toward the cursor.
- ⌨️ **The arrow keys always work.** No focus traps, no "click the image first". ← and → move through the folder, sorted the way you'd sort it (`img2` before `img10`).
- 🔄 **Rotations save themselves.** Press R and it's done. JPEGs are rotated losslessly (only the EXIF orientation changes). Undo is one key away.
- ✂️ **Quick fixes built in.** Crop, flip, brightness, contrast, saturation and warmth, previewed live. Nothing is saved until you say so.
- ✏️ **Mark it up.** Pen, highlighter, arrows, boxes, circles, text and blur, straight on the photo. Copy the result with Ctrl+C and paste it into a chat.
- ⭐ **Sort through a shoot.** Turn on Pick and reject, then pick (P) or reject (X), give stars, show only the keepers and compare two shots side by side. Picks and rejects can stay marked, move into folders, or (rejects) go straight to the Recycle Bin.
- 📷 **HEIC and camera RAW.** iPhone photos and RAW files from Canon, Nikon, Sony, Fujifilm and others open like any JPEG.
- 🎨 **Nine looks.** Dark, light, Midnight, True black (for OLED screens), Forest, Plum, Nightshade (black and violet), Paper and Rose, or simply match Windows.
- 🌏 **English, Deutsch, Español, Русский, 中文, 日本語 and 한국어.** In the language of Windows, or the one you choose in Settings.
- 🪶 **Small and private.** One ~20 MB installer, no admin rights, no telemetry. The only network call is the optional update check to GitHub.
- 🔁 **Updates itself, safely.** One click installs the newest release from this page and reopens Gazou. Every update is signed, and Gazou checks the signature before it runs anything.

## A closer look

<table>
  <tr>
    <td width="50%"><img src="docs/screenshots/edit.jpg" alt="Edit panel with a crop box, markup and brightness, contrast, saturation and warmth sliders" /></td>
    <td width="50%"><img src="docs/screenshots/info.jpg" alt="Info panel showing size, dimensions, camera, lens, exposure and a histogram" /></td>
  </tr>
  <tr>
    <td><b>Crop and adjust.</b> Free or fixed ratios (1:1, 4:3, 16:9), live sliders, Save or Save as. Leaving with unsaved edits asks first.</td>
    <td><b>Know your photo.</b> Size, dimensions, camera, lens, aperture, shutter, ISO and when it was taken, with a histogram.</td>
  </tr>
  <tr>
    <td><img src="docs/screenshots/markup.jpg" alt="Markup on a photo: a circle, an arrow, text and a pen line, with the tools along the bottom" /></td>
    <td><img src="docs/screenshots/compare.jpg" alt="Two photos side by side, with picks, rejects and stars on the filmstrip" /></td>
  </tr>
  <tr>
    <td><b>Mark it up.</b> Pen, highlighter, arrows, shapes, text and blur, then save it or copy it into a chat.</td>
    <td><b>Pick the best one.</b> Compare two photos with zoom and pan kept in step, and give picks, rejects and stars.</td>
  </tr>
  <tr>
    <td><img src="docs/screenshots/themes.jpg" alt="Gazou in its nine themes: Dark, Light, Midnight, True black, Forest, Plum, Nightshade, Paper and Rose" /></td>
    <td><img src="docs/screenshots/settings.jpg" alt="Settings with default viewer status and the theme picker" /></td>
  </tr>
  <tr>
    <td><b>Make it yours.</b> Nine themes, from True black for OLED screens to warm Paper, or follow Windows' light and dark.</td>
    <td><b>Settings that matter.</b> See which image types open in Gazou, choose how it opens (as you left it, maximized or fullscreen), mouse wheel behaviour and more.</td>
  </tr>
</table>

<div align="center">
<img src="docs/screenshots/shortcuts.jpg" alt="Keyboard shortcut sheet" width="640" /><br/>
<sub>Everything has a key. Press <kbd>?</kbd> in the app to see them all.</sub>
</div>

## Install

1. Download **`Gazou-Setup-x.y.z.exe`** from [the latest release](https://github.com/invictus-1/gazou/releases/latest).
2. Run it. It installs for your user only, into `%LOCALAPPDATA%\Programs\Gazou`, with no admin prompt.
3. On the last screen, click **Make it my default viewer** so a double-click opens Gazou. You can do this later in **Gazou → Settings**.

<div align="center">
<img src="docs/screenshots/setup.jpg" alt="Gazou Setup: welcome, installing and done screens" width="900" />
</div>

Gazou appears in the Start menu, in **Open with**, and in **Settings → Apps**, where you can uninstall it like any other app. Its own copies of pictures always go. Your settings, picks and stars stay unless you tick the box that removes them too.

If your PC is missing WebView2, Setup offers to get it from Microsoft.

For scripted installs, `Gazou-Setup-x.y.z.exe --silent` installs (or updates) with no window and makes no desktop shortcut; `"%LOCALAPPDATA%\Programs\Gazou\Uninstall Gazou.exe" --uninstall --silent` removes it again.

> Windows SmartScreen may warn about a new, unsigned app. Click **More info → Run anyway**. Every release is built from this repository.

## Keyboard

| | |
| --- | --- |
| <kbd>←</kbd> <kbd>→</kbd> | Previous / next image (<kbd>Home</kbd> <kbd>End</kbd> for first / last) |
| <kbd>+</kbd> <kbd>−</kbd> or wheel | Zoom (<kbd>0</kbd> fit, <kbd>1</kbd> actual size) |
| <kbd>R</kbd> / <kbd>Shift</kbd>+<kbd>R</kbd> | Rotate right / left, saved automatically |
| <kbd>H</kbd> <kbd>V</kbd> | Flip horizontal / vertical |
| <kbd>E</kbd> <kbd>C</kbd> <kbd>I</kbd> | Edit panel, crop, info panel |
| <kbd>M</kbd> | Markup: draw, arrows, shapes, text, blur |
| <kbd>K</kbd> | Colour picker with magnifier |
| <kbd>P</kbd> <kbd>X</kbd> <kbd>U</kbd> | Pick, reject, clear the flag (once Pick and reject is on) |
| <kbd>Ctrl</kbd>+<kbd>1</kbd> … <kbd>5</kbd> | Stars (<kbd>Ctrl</kbd>+<kbd>0</kbd> clears) |
| <kbd>S</kbd> | Compare side by side |
| <kbd>Ctrl</kbd>+<kbd>S</kbd> | Save (<kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>S</kbd> Save as) |
| <kbd>Ctrl</kbd>+<kbd>E</kbd> | Export a copy: resize, convert, leave out location |
| <kbd>Ctrl</kbd>+<kbd>C</kbd> / <kbd>Ctrl</kbd>+<kbd>V</kbd> | Copy the image with your edits / open a pasted picture |
| <kbd>Ctrl</kbd>+<kbd>Z</kbd> | Undo, including rotations and deletes |
| <kbd>Delete</kbd> | Move to Recycle Bin, with Undo |
| <kbd>F</kbd> / <kbd>F11</kbd> | Fullscreen, with auto-hiding toolbar |
| <kbd>F5</kbd> | Slideshow (<kbd>Space</kbd> pauses) |
| <kbd>T</kbd> | Show or hide the filmstrip (<kbd>Ctrl</kbd>+<kbd>T</kbd> keeps Gazou on top) |
| <kbd>Ctrl</kbd>+<kbd>,</kbd> | Settings |

## Everything it does

| | |
| --- | --- |
| **Formats** | JPEG, PNG, GIF (animated), WebP, AVIF, BMP, TIFF, ICO, SVG, HEIC/HEIF and camera RAW (CR2, CR3, NEF, ARW, DNG, RAF, ORF and RW2). HEIC uses Windows' own HEIF codec; if it's missing, Gazou offers the free Microsoft Store extension. RAW files show the full-size preview the camera saved inside them, turned the right way up. |
| **Viewing** | Fit to window (up or down), 100%, wheel zoom toward the cursor, drag to pan, double-click toggles fit / 100%. Neighbours are decoded ahead, one at a time once the current image is up. |
| **Speed** | Files on local drives are read directly by WebView2 instead of passing through the app, the launch image starts loading before the interface has, and thumbnails wait until the photo you opened is showing. |
| **Folder** | Follows the order of the Explorer window showing the folder, so ← → match what you see there. Or sort by name, date modified, date taken, size or type, either way round. Filmstrip with cached thumbnails (uses the photo's embedded EXIF thumbnail when it can). |
| **Culling** | Off until you turn on Pick and reject (Settings, or the Sort and filter menu). Pick, reject and 0–5 stars, shown on the filmstrip and kept by Gazou. Filter to picks, unflagged, rejects or a star rating; Pick and Reject can move on to the next photo. In Settings, choose what each does: just mark it, move it into a folder (a Picks or Rejects folder next to the photo, or one you choose), or for rejects, straight to the Recycle Bin. Every move has Undo. Or delete all marked rejects in one go. Compare two photos side by side with zoom and pan kept in step. |
| **Markup** | Pen, highlighter, arrow, rectangle, ellipse, text, blur and eraser, eight colours, three sizes, Shift for straight lines and squares. Marks follow crops and rotations, and are saved into the image or copied with it. |
| **Export** | A copy as JPEG, PNG or WebP, at a chosen quality and long edge (4K, 2560, 1920, 1280…), with its size shown before you save. Keep all photo information, everything but the location, or nothing. Saved JPEGs keep their camera details. |
| **Rotate** | JPEG and TIFF: only the orientation tag changes, pixels untouched. PNG, WebP, BMP: rotated and re-encoded losslessly. Several presses become one write. Can be turned off in Settings. |
| **Edit** | Flip, crop (free, original, 1:1, 4:3, 16:9), brightness, contrast, saturation, warmth. Never auto-saved. Saving over an animation or a TIFF with several pages is refused, since it would keep only one picture; Save as works. |
| **Files** | Delete to Recycle Bin with Undo (on a drive without one, Gazou asks before deleting for good), Shift+Delete for permanent, copy image (with your edits), paste a picture or copied files, drag the photo out into another app, copy path, show in folder, open with, set as desktop background. |
| **Tools** | Histogram, colour picker with a magnifier (copies the hex value), photo location in Info. |
| **Window** | Opens maximized the first time, then the way you left it: same size and place, maximized or fullscreen. Or always maximized, or always fullscreen. Keep on top with Ctrl+T. |
| **Settings** | Default viewer status and a shortcut to Windows' Default apps, theme (nine themes, or match Windows), how Gazou opens, filmstrip, enlarge small images, mouse wheel (zoom or next/previous), slideshow speed, pick and reject (on or off, and what Pick and Reject do), auto-save rotations, ask before deleting, automatic update checks. |
| **Updates** | More → Check for updates… shows the newest release's notes and installs it in one click. It also checks quietly once a day; you can turn that off. |

Rotating GIF, animated PNG/WebP, SVG, AVIF, ICO, HEIC and RAW is on screen only; save an edited copy to keep it.

## Privacy

Gazou never uploads your images or anything about them. Picks, rejects and stars are kept in Gazou's own data folder, not written into your files. It makes one kind of network request: asking GitHub for the latest release (once a day, or when you click **Check for updates**). Turn that off in Settings and Gazou works completely offline. Settings and window size stay on your PC, and so do the copies of pictures Gazou makes to show them faster: small ones for the filmstrip, full-size ones of HEIC, RAW and TIFF, and pasted ones. A copy goes when you delete its picture in Gazou, and otherwise after 60 to 180 days without use; pasted ones after a week.

When something goes wrong, Gazou writes down what, in which part of it, and when: fixed sentences and numbers only. Never a file or folder name, what a picture shows, what kind of file it was, or anything you type. Entries older than 30 days are removed and nothing is ever sent. **Settings → Problems** shows the whole list, copies it for when you ask for help, empties it or switches it off.

---

## Part of the 生活 Suite

<a href="https://github.com/invictus-1/Seikatsu/releases/latest"><img src="https://raw.githubusercontent.com/invictus-1/Seikatsu/main/docs/banner.svg" width="100%" alt="Seikatsu: one home for the whole suite"></a>

Gazou is one of the apps in the 生活 Suite. [**Seikatsu**](https://github.com/invictus-1/Seikatsu/releases/latest) is the hub: pick the apps you want, install them together, and update them all from one window. [See the whole suite](https://github.com/invictus-1/Seikatsu).

## For developers

Gazou is built with [Tauri 2](https://tauri.app) (Rust) and React + TypeScript. Design rules, tokens and components live in the Gazou Design System; `src/styles/tokens.css` and `src/styles/components.css` are copied from it.

### Run it

You need Rust (stable, MSVC), Node 20+, the Visual Studio C++ build tools, and WebView2 (built into Windows 11).

```powershell
npm install
npm run tauri dev
```

Open a specific image in dev mode:

```powershell
npm run tauri dev -- -- "C:\path\to\photo.jpg"
```

### Tests

```powershell
cargo test --manifest-path src-tauri/Cargo.toml
npx tauri build --no-bundle
node tests/e2e/run.mjs src-tauri/target/release/gazou.exe
node tests/e2e/marks.mjs src-tauri/target/release/gazou.exe
```

The Rust tests cover lossless rotation, RAW preview extraction and photo-information handling. `tests/e2e/run.mjs` starts the built app on a copy of `tests/fixtures/` (synthetic photos, a stand-in RAW file and a HEIC) with its own profile, and drives it over the WebView2 debugging port: opening, sorting, rotating, RAW and HEIC, ratings and filters, markup, saving, export, the colour picker, compare and the Recycle Bin. Set `GAZOU_E2E_CLIPBOARD=1` to include the copy and paste checks, which use the clipboard. `tests/e2e/marks.mjs` gives picks and stars in two windows at once, ends one while it saves, and damages their file. GitHub Actions runs all of it on every push ([`.github/workflows/ci.yml`](.github/workflows/ci.yml)) and before every release.

### Build the installer

```powershell
npm run setup
```

This builds Gazou, then **Gazou Setup** (`installer/`), an animated installer that carries Gazou inside it, and copies it to `Gazou Setup.exe` in the project folder. Setup installs for the current user into `%LOCALAPPDATA%\Programs\Gazou`, adds Start menu and (optionally) desktop shortcuts, registers Gazou for its image types, and adds an uninstaller to **Settings → Apps** (the same exe, run with `--uninstall`).

To preview the setup screens in a browser without installing anything, serve the `installer` folder and open `preview/`. It fakes the backend: add `?mode=uninstall`, `?mode=update`, `?installed=0.0.9`, `?fail=in_use` or `?v=1.2.3` to see the other states.

### Release an update

```powershell
npm run release -- 0.2.0
```

This sets the version in every file that has one, builds `Gazou-Setup-0.2.0.exe` and commits. Once that file is tested and signed, the same command with a file of release notes after the version tags, pushes and publishes it.

Updates are signed with the suite's minisign key, which stays on the maintainer's PC, so getting into the GitHub account isn't enough to make a fake update. Its public half is `src-tauri/update-key.pub`, built into Gazou. (Gazou 0.6.1 and older expect the old key. 0.6.2, the last release signed with it, moves them over.) Gazou won't install an update whose signature doesn't match, so keep a backup of the private key: without it, installed copies can't be updated in place.

### Layout

- `src-tauri/src/lib.rs`: folder listing, thumbnails, rotation, saving, Recycle Bin, clipboard, Explorer and wallpaper commands
- `src-tauri/src/pixels.rs`: opens pictures within a memory limit, and keeps colour profiles and text when writing them back
- `src-tauri/src/kept.rs`: what a picture's file holds beside its pixels: what saving over it keeps, and what the page asks about first
- `src-tauri/src/orient.rs`: lossless JPEG and TIFF rotation through the Orientation tag (with tests: `cargo test` in `src-tauri`)
- `src-tauri/src/folderhost.rs`: serves local drives to the webview directly, and keeps the webview on Gazou's own pages
- `src-tauri/src/winstate.rs`: remembers the window's size, place, maximized and fullscreen state
- `src-tauri/src/update.rs`: update check, download, signature check and hand-off to the setup (`src/Updates.tsx` is its page)
- `src-tauri/src/defaults.rs`: default viewer status and the Default apps shortcut
- `src-tauri/src/wic.rs`: HEIC through Windows Imaging Component; `src-tauri/src/rawpreview.rs`: a RAW file's embedded JPEG
- `src-tauri/src/metadata.rs`: carries EXIF into saved JPEGs, optionally without the location
- `src-tauri/src/shellorder.rs`: the open Explorer window's sort order; `src-tauri/src/dragout.rs`: dragging a photo into another app
- `src-tauri/src/ratings.rs`: picks, rejects and stars
- `src-tauri/src/problems.rs`: the list of problems; `problem_list.rs`: all it can say; `problem_share.rs`: how several open Gazous share it; `trouble.rs`: its place in Gazou (`src/Problems.tsx` is its page)
- `src/App.tsx`: app state, keyboard map, menus, dialogs; `src/Settings.tsx`: the Settings page; `src/styles/themes.css`: the themes
- `public/early.js`: starts loading the launch image before the app's code has loaded
- `src/Stage.tsx`: fit, zoom and pan; `src/Crop.tsx`: crop box; `src/Filmstrip.tsx`: thumbnails
- `src/edit.ts`: the edit maths, shared by the on-screen preview and the saved file; `src/marks.ts`: markup shapes, drawn on screen and into the saved file
- `src/Markup.tsx`, `src/Compare.tsx`, `src/Export.tsx`, `src/Histogram.tsx`: markup, compare, export and histogram
- `tests/page/`: tests of the page without a window (`npm test`), and `look.mjs` to see it in a browser with made-up pictures; `tests/e2e/`, `tests/fixtures/`: end-to-end tests; `winget/`: Windows Package Manager manifests
- `src/ui/`: the design system's components in TypeScript
- `installer/src-tauri/src/main.rs`: Gazou Setup (copy, file-type registration, shortcuts, uninstall); `forget.rs`: what the uninstaller does with Gazou's own data; `installer/ui/`: its animated screens
- `docs/screenshots/`: the pictures in this README, taken from the real app with generated sample landscapes

## License

[GPLv3](LICENSE) with [additional terms](ADDITIONAL-TERMS.md). [What the installer includes](THIRD_PARTY.md). Versions up to 0.5.1 were MIT.

Gazou is free. Use it, change it and share it. If you share it, include the source code, keep the credits, and don't pass it off as your own. This page is its only home: if you paid someone for it, the money didn't go to the people who made it.
