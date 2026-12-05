# Gazou

**Download:** the latest `Gazou-Setup-x.y.z.exe` from [Releases](https://github.com/invictus-1/gazou/releases/latest).

A fast, quiet image viewer for Windows. Open an image and the whole folder is ready: ← and → always work, every image fits the window, and rotation saves itself (losslessly for JPEG) with an Undo.

Built with [Tauri 2](https://tauri.app) (Rust) and React. Design rules, tokens and components live in the Gazou Design System artifact; `src/styles/tokens.css` and `src/styles/components.css` are copied from it.

## Run it

Requirements: Rust (stable, MSVC), Node 20+, the Visual Studio C++ build tools, and WebView2 (built into Windows 11).

```powershell
npm install
npm run tauri dev
```

Open a specific image in dev mode:

```powershell
npm run tauri dev -- -- "C:\path\to\photo.jpg"
```

## Build the installer

```powershell
npm run setup
```

This builds Gazou, then **Gazou Setup** (`installer/`), an animated installer that carries Gazou inside it, and copies it to `Gazou Setup.exe` in the project folder. Setup installs for the current user (no admin) into `%LOCALAPPDATA%\Programs\Gazou`, adds Start menu and (optionally) desktop shortcuts, registers Gazou for JPEG, PNG, GIF, WebP, AVIF, BMP, ICO, TIFF and SVG, and lists it in **Settings → Apps** with an uninstaller (the same exe, run with `--uninstall`). Its last screen has a button that opens **Settings → Default apps** on Gazou's page, where you pick Gazou for each file type (some Windows versions also show a **Set default** button that does them all).

To preview the setup screens in a browser without installing anything, serve the `installer` folder and open `preview/` (it fakes the backend; add `?mode=uninstall`, `?mode=update`, `?installed=0.0.9` or `?fail=in_use` to see the other states).

`npm run tauri build` still produces the plain NSIS installer in `src-tauri\target\release\bundle\nsis\`, if you ever want it.

## What it does

| | |
| --- | --- |
| Viewing | Fit to window (up or down), 100%, wheel zoom toward the cursor, drag to pan, double-click toggles fit / 100%. Neighbours are decoded ahead so ← → are instant. |
| Folder | Natural sort (`img2` before `img10`), filmstrip with cached thumbnails (uses the photo's embedded EXIF thumbnail when it can). |
| Rotate | R / Shift+R. JPEG: only the EXIF orientation changes, pixels untouched. PNG, WebP, BMP, TIFF: rotated and re-encoded losslessly. Saved after a short pause, so several presses are one write. Undo in the toast or Ctrl+Z. |
| Edit | Flip, crop (free, original, 1:1, 4:3, 16:9), brightness, contrast, saturation, warmth. Never auto-saved: Save (Ctrl+S) or Save as (Ctrl+Shift+S). Leaving with unsaved edits asks first. |
| Files | Delete to Recycle Bin with Undo, Shift+Delete for permanent, copy image, copy path, show in folder, open with, set as desktop background. |
| Settings | More → Settings (Ctrl+,), or Settings on the start screen. Default viewer: shows which image types open in Gazou and takes you to Gazou's page in Windows' Default apps to change it. Also theme (dark, light, match Windows), filmstrip, enlarge small images, mouse wheel (zoom or next/previous), slideshow speed, auto-save rotations, ask before deleting, automatic update checks. |
| Updates | More → Check for updates… asks GitHub for the latest release, shows its notes, and installs it in one click (Gazou closes, the setup runs and reopens Gazou). It also checks quietly once a day; turn that off on the same page. |
| Other | Info panel with camera data, fullscreen with auto-hiding toolbar, slideshow (F5), light and dark themes, keyboard shortcut sheet (?). |

Not yet: HEIC and camera RAW files are listed but show a "can't be shown yet" message; rotating GIF, SVG, AVIF and ICO is on screen only.

## Release an update

```powershell
npm run release -- 0.2.0
```

This sets the version in every file that has one, commits, tags `v0.2.0` and pushes. GitHub Actions (`.github/workflows/release.yml`) then builds Gazou Setup on Windows and publishes it as release `v0.2.0` with the file `Gazou-Setup-0.2.0.exe`. The release notes are generated from the commits; edit them on GitHub if you like, since Gazou shows them on its update page. Installed copies see the update the next time they check.

## Layout

- `src-tauri/src/lib.rs`: folder listing, thumbnails, rotation, saving, Recycle Bin, clipboard, Explorer and wallpaper commands
- `src-tauri/src/orient.rs`: lossless JPEG rotation through the EXIF Orientation tag (with tests: `cargo test` in `src-tauri`)
- `src/App.tsx`: app state, keyboard map, menus, dialogs
- `src/Stage.tsx`: fit, zoom and pan; `src/Crop.tsx`: crop box; `src/Filmstrip.tsx`: thumbnails
- `src-tauri/src/update.rs`: update check, download and hand-off to the setup (`src/Updates.tsx` is its page)
- `src/edit.ts`: the edit maths, shared by the on-screen preview and the saved file
- `src/ui/`: the design system's components in TypeScript
- `installer/src-tauri/src/main.rs`: Gazou Setup (copy, file-type registration, shortcuts, uninstall); `installer/ui/`: its animated screens

## License

[MIT](LICENSE). The bundled IBM Plex fonts are under the SIL Open Font License.
