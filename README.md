<p align="center">
  <img src="https://bramble-apps.github.io/logo/bramble-mark.svg" width="88" alt="Bramble Office">
</p>

<h1 align="center">Bramble Office</h1>

<p align="center">
  <b>Keydeck</b> · <b>Values</b> · <b>Letters</b><br>
  Free desktop apps that open, edit and save Apple Keynote, Numbers and Pages files,<br>
  and work with PowerPoint, Excel and Word too. For Linux, Windows and macOS.
</p>

<p align="center">
  <a href="https://bramble-apps.github.io">Website</a> ·
  <a href="https://github.com/bramble-apps/bramble-office/releases/latest">All downloads</a> ·
  <a href="CONTRIBUTING.md">Contribute</a> ·
  <a href="https://github.com/bramble-apps/bramble-office/issues">Report a problem</a> ·
  <a href="https://www.paypal.com/donate/?hosted_button_id=5EP8EM86U9P7Q">Support development</a>
</p>

## Install with one command

Installs all four apps (Keydeck, Letters, Values and Bramble Notes) from the latest release, with app-menu or
Start-menu shortcuts. No administrator rights needed; run the same command again to update.

**Linux** (x86_64) and **macOS**, in a terminal:

```sh
curl -fsSL https://raw.githubusercontent.com/bramble-apps/bramble-office/main/install.sh | sh
```

**Windows**, in PowerShell:

```powershell
irm https://raw.githubusercontent.com/bramble-apps/bramble-office/main/install.ps1 | iex
```

On Linux the apps go into `~/.local/share/bramble-office` (unpacked, so they run without FUSE), with
launchers `keydeck`, `letters`, `values` and `bramble-notes` in `~/.local/bin`. On macOS they go into `~/Applications`, and
on Windows into `%LOCALAPPDATA%\Programs\Bramble Office`, with Start-menu and desktop shortcuts.
To remove them, run `curl -fsSL https://raw.githubusercontent.com/bramble-apps/bramble-office/main/install.sh | sh -s -- --uninstall`
(Linux, macOS) or `& ([scriptblock]::Create((irm https://raw.githubusercontent.com/bramble-apps/bramble-office/main/install.ps1))) -Uninstall`
(Windows). Your documents are never touched.

## Download

| System | Download |
|---|---|
| **Windows** 10 and 11 (64-bit): Keydeck, Values, Letters and Bramble Notes | [![Download for Windows](https://img.shields.io/badge/Windows-Download-0078D4?style=for-the-badge&logo=windows&logoColor=white)](https://github.com/bramble-apps/bramble-office/releases/latest/download/Bramble-Office-windows-x86_64.zip) |
| **macOS**, Apple silicon (M1 and later), macOS 11+ | [![Download for Apple silicon](https://img.shields.io/badge/macOS-Apple_silicon-111111?style=for-the-badge&logo=apple&logoColor=white)](https://github.com/bramble-apps/bramble-office/releases/latest/download/Bramble-Office-macos-apple-silicon.zip) |
| **macOS**, Intel Macs, macOS 10.15+ | [![Download for Intel Macs](https://img.shields.io/badge/macOS-Intel-555555?style=for-the-badge&logo=apple&logoColor=white)](https://github.com/bramble-apps/bramble-office/releases/latest/download/Bramble-Office-macos-intel.zip) |
| **Linux** AppImages (x86_64): one file per app, nothing to install | [![Keydeck AppImage](https://img.shields.io/badge/Keydeck-AppImage-c2306a?style=for-the-badge&logo=linux&logoColor=white)](https://github.com/bramble-apps/bramble-office/releases/latest/download/Keydeck-x86_64.AppImage) [![Values AppImage](https://img.shields.io/badge/Values-AppImage-8e3a8a?style=for-the-badge&logo=linux&logoColor=white)](https://github.com/bramble-apps/bramble-office/releases/latest/download/Values-x86_64.AppImage) [![Letters AppImage](https://img.shields.io/badge/Letters-AppImage-5a7f3c?style=for-the-badge&logo=linux&logoColor=white)](https://github.com/bramble-apps/bramble-office/releases/latest/download/Letters-x86_64.AppImage) [![Bramble Notes AppImage](https://img.shields.io/badge/Notes-AppImage-c99a06?style=for-the-badge&logo=linux&logoColor=white)](https://github.com/bramble-apps/bramble-office/releases/latest/download/Bramble-Notes-x86_64.AppImage) |
| **Linux** Flatpak bundles (x86_64): one file per app, sandboxed | [![Keydeck Flatpak](https://img.shields.io/badge/Keydeck-Flatpak-c2306a?style=for-the-badge&logo=flatpak&logoColor=white)](https://github.com/bramble-apps/bramble-office/releases/latest/download/Keydeck-x86_64.flatpak) [![Values Flatpak](https://img.shields.io/badge/Values-Flatpak-8e3a8a?style=for-the-badge&logo=flatpak&logoColor=white)](https://github.com/bramble-apps/bramble-office/releases/latest/download/Values-x86_64.flatpak) [![Letters Flatpak](https://img.shields.io/badge/Letters-Flatpak-5a7f3c?style=for-the-badge&logo=flatpak&logoColor=white)](https://github.com/bramble-apps/bramble-office/releases/latest/download/Letters-x86_64.flatpak) [![Bramble Notes Flatpak](https://img.shields.io/badge/Notes-Flatpak-c99a06?style=for-the-badge&logo=flatpak&logoColor=white)](https://github.com/bramble-apps/bramble-office/releases/latest/download/Bramble-Notes-x86_64.flatpak) |
| **Android** 8+, tablets and phones (64-bit ARM): one app each. *Beta* | [![Keydeck for Android](https://img.shields.io/badge/Keydeck-Android-c2306a?style=for-the-badge&logo=android&logoColor=white)](https://github.com/bramble-apps/bramble-office/releases/latest/download/Keydeck-android.apk) [![Values for Android](https://img.shields.io/badge/Values-Android-8e3a8a?style=for-the-badge&logo=android&logoColor=white)](https://github.com/bramble-apps/bramble-office/releases/latest/download/Values-android.apk) [![Letters for Android](https://img.shields.io/badge/Letters-Android-5a7f3c?style=for-the-badge&logo=android&logoColor=white)](https://github.com/bramble-apps/bramble-office/releases/latest/download/Letters-android.apk) [![Bramble Notes for Android](https://img.shields.io/badge/Notes-Android-c99a06?style=for-the-badge&logo=android&logoColor=white)](https://github.com/bramble-apps/bramble-office/releases/latest/download/Bramble-Notes-android.apk) |
| **Android** with [Obtainium](https://github.com/ImranR98/Obtainium): installs from these releases and keeps the apps up to date | [<img src="https://bramble-apps.github.io/img/badge-obtainium.png" alt="Get it on Obtainium" height="40">](https://bramble-apps.github.io/obtainium.html?app=all) [Keydeck](https://bramble-apps.github.io/obtainium.html?app=keydeck) · [Values](https://bramble-apps.github.io/obtainium.html?app=values) · [Letters](https://bramble-apps.github.io/obtainium.html?app=letters) · [Notes](https://bramble-apps.github.io/obtainium.html?app=notes) |
| **Web (Browser / WebAssembly)**: static bundles for Keydeck, Values and Letters | [Published browser bundles](https://github.com/Mantiq-com/bramble-office/releases/tag/host-bridge-2) |
| **Linux**, all four apps in one archive (x86_64) | [![Download for Linux](https://img.shields.io/badge/Linux-.tar.gz-333333?style=for-the-badge&logo=linux&logoColor=white)](https://github.com/bramble-apps/bramble-office/releases/latest/download/Bramble-Office-linux-x86_64.tar.gz) |

Free and open source (GPL-3.0). No account, no subscription, no tracking.

<p align="center">
  <img src="https://bramble-apps.github.io/img/app-kd1.jpg" width="820" alt="Keydeck editing a presentation">
</p>

## The apps

| | App | For | Opens and saves | Also works with |
|---|---|---|---|---|
| <img src="https://bramble-apps.github.io/img/keydeck.png" width="40"> | **Keydeck** | Presentations | Keynote `.key` | PowerPoint `.pptx`; exports PDF, images, movies, animated GIFs, HTML |
| <img src="https://bramble-apps.github.io/img/values.png" width="40"> | **Values** | Spreadsheets | Numbers `.numbers` | Excel `.xlsx`, CSV, TSV; exports PDF, CSV, Excel |
| <img src="https://bramble-apps.github.io/img/letters.png" width="40"> | **Letters** | Word processing and page layout | Pages `.pages` | Word `.docx`, RTF, HTML, Markdown, text; exports PDF, Word, RTF, EPUB, HTML |

iWork files are read and written natively, not converted: what you don't touch is saved back exactly as it
was, so a document can go back and forth with a Mac. Highlights:

- **Keydeck:** transitions and builds including Magic Move, dynamic backgrounds, presenter display,
  recorded slideshows, charts linked to tables, 18 built-in themes, and **Keydeck Remote**: run a
  slideshow on your computer from an Android phone on the same Wi-Fi, with your notes, the next slide,
  a timer and a laser pointer.
- **Values:** formulas, charts, pivot tables, categories, filters, conditional highlighting, Excel files kept
  as Excel.
- **Letters:** live text wrap around pictures and shapes, styles, tables, lists, sections, Word files kept
  as Word, a page layout mode.
- **All three:** the Content Hub (openly licensed photos and illustrations from Wikimedia Commons, and over
  1,200 shapes), a colour picker, liquid glass or solid looks, light and dark themes, adjustable scaling.

## Installing and first launch

### Windows

1. Unzip `Bramble-Office-windows-x86_64.zip` (right-click, **Extract All**).
2. Open the `bramble-office` folder and start `keydeck.exe`, `values.exe` or `letters.exe`.
3. The apps aren't code-signed yet, so Windows may say *Windows protected your PC*: choose **More info**,
   then **Run anyway**.

Needs Windows 10 or 11, 64-bit, and a graphics card with DirectX 12, Vulkan or OpenGL 3.3 (any PC from the
last ten years). Nothing else to install.

### macOS

1. Unzip the download for your Mac: **Apple silicon** for M1 and later, **Intel** for older Macs. (Apple
   menu > About This Mac shows which you have.)
2. Drag Keydeck, Values, Letters and Bramble Notes into **Applications**.
3. The apps aren't notarized yet: the first time, **right-click (or Control-click) the app and choose Open**,
   then Open again. If macOS says the app is damaged, run this once in Terminal:

   ```sh
   xattr -cr /Applications/Keydeck.app /Applications/Values.app /Applications/Letters.app "/Applications/Bramble Notes.app"
   ```

Apple silicon builds need macOS 11 Big Sur or later; Intel builds need macOS 10.15 Catalina or later.

### Linux

**AppImage** (any distribution): download the app, make it executable and run it.

```sh
chmod +x Keydeck-x86_64.AppImage
./Keydeck-x86_64.AppImage
```

**Flatpak** (any distribution with Flatpak): download the app's `.flatpak` file and install it. The
freedesktop runtime it needs comes from Flathub the first time.

```sh
flatpak install --user Keydeck-x86_64.flatpak
flatpak run io.github.bramble_apps.Keydeck
```

Update by installing a newer file the same way. In the sandbox, files open and save through the
system's file chooser; printing, speaking text and Notes' fingerprint unlock may not be available.

**Archive:** unpack it and run the apps from the `bramble-office` folder (copy them to `~/.local/bin` to
have them on your `PATH`).

```sh
tar -xzf Bramble-Office-linux-x86_64.tar.gz
./bramble-office/keydeck
```

**Requirements:** x86_64 with glibc 2.35 or newer (Ubuntu 22.04, Debian 12, Fedora 36, Linux Mint 21,
openSUSE Leap 15.5 and later), and Vulkan or OpenGL 3.3 graphics drivers (Mesa on most systems), on Wayland
or X11. The AppImages carry the keyboard and input libraries themselves; for the archive, and for video and
sound, install these:

| Distribution | Command |
|---|---|
| Ubuntu, Debian, Mint | `sudo apt install libxkbcommon-x11-0 libxcursor1 libxrandr2 libxi6 mesa-vulkan-drivers ffmpeg` |
| Fedora | `sudo dnf install libxkbcommon-x11 libXcursor libXrandr libXi mesa-vulkan-drivers ffmpeg` |
| Arch, Manjaro | `sudo pacman -S libxkbcommon-x11 libxcursor libxrandr libxi vulkan-icd-loader ffmpeg` |

On Ubuntu, "Unable to locate package ffmpeg" means the *universe* software source is off (common on a fresh
install). Turn it on, then run the install command again:

```sh
sudo add-apt-repository universe && sudo apt update
```

`ffmpeg` plays and exports movies and sound; everything else works without it. Keydeck downloads the
`yt-dlp` helper itself the first time you add a web video. If an AppImage doesn't start because the system
has no FUSE, run it with `--appimage-extract-and-run`.

### Android (beta)

The Android versions are in beta: expect some bugs, and keep copies of important files.

1. On the tablet or phone, download `Keydeck-android.apk`, `Values-android.apk` or `Letters-android.apk`.
2. Open it from the notification or the Downloads app. The first time, Android asks to allow installing
   apps from your browser or file manager: allow it, go back and tap **Install**.
3. The apps aren't on Google Play yet, so Play Protect may warn about an unknown app: choose
   **Install anyway**.

To get updates automatically, use [Obtainium](https://github.com/ImranR98/Obtainium) instead: install it,
then open [this page](https://bramble-apps.github.io/obtainium.html?app=all) on the phone or tablet and tap **Open in Obtainium** (or pick a single
app there). By hand: in Obtainium, add `https://github.com/bramble-apps/bramble-office` and set
**Filter APKs by regular expression** to the app's file, for example `^Letters-android\.apk$`.

Needs Android 8 or later on a 64-bit ARM device (almost every phone and tablet since 2017). The apps
have the same features as the desktop apps with a touch layout: bigger controls, menus and windows that
come up as sheets on a phone, and the full layout on a tablet or an unfolded phone. Files open with
Android's file picker (Google Drive, Downloads, USB drives and so on), and saving writes back to the same
place. Keydeck for Android is also the remote for Keydeck on your computer (Play > Keydeck Remote…; on the
computer, Settings > Remotes). Things that need desktop programs (movie export, screen recording) aren't
available on Android.

### Web (WebAssembly)

The web fork tracks stable releases of upstream Bramble Office. The selected
upstream revision is [v0.6.2](https://github.com/bramble-apps/bramble-office/releases/tag/v0.6.2)
at `7629793b6244e19429253807447d535bb1265c03`, retrieved on 2026-12-03.
Upstream distributes native and Android applications, not the three browser
bundles. The fork retains the WebAssembly runtime, in-memory file operations,
parent bridge, blank iWork templates and archive packaging. The new upstream
synced-folder feature is enabled on native targets only; hosted browser files
continue to use the parent file exchange rather than local or remote sync.
The disk-backed custom theme picker and watcher are also native-only, since
the browser has no local themes directory or process launcher. Embedded
editors still accept the session appearance command.
To replace this fork, upstream must provide the browser bundles and the
same-origin file, command and preview behavior.

The three candidate `host-bridge-3` archives were built from fork revision
`97ccf21e7af7cef1d8468bcc548df2469223fe2c` using
`tools/build-web.sh --package-tag host-bridge-3`, Rust
`1.102.0-nightly (852931e6d 2026-12-01)` and Trunk `0.22.2`.

| Archive | SHA-256 |
| --- | --- |
| `keydeck-web-host-bridge-3.tar.gz` | `d9bd7f35eed1a3fd66956e6c719f9aa877da7bda78fbff1522e2b359e2518547` |
| `values-web-host-bridge-3.tar.gz` | `7719e4eabbe9eb5955f20d39ed049171c4b8e1b5d5ada8eca81548ed37555919` |
| `letters-web-host-bridge-3.tar.gz` | `da09254ae5fd725a63d212d67eab10c63ab224fa127a90d26cf94814b7c33e1e` |

Headless Chrome exercises of all three embedded editors passed blank
template opening, host creation, native Save and Save As, PDF and
Office export, appearance, command refusal, origin/source validation,
and disposal. A real UI edit to the presentation title, sheet cell and
document body was saved and reopened; the exported Office XML from both
the new build and `host-bridge-2` contained the edited text. No external
requests, missing resources, console errors or page exceptions were
observed. Each archive contains the matching Wasm, its blank document and
the license. These archives have not yet been published.

The native `cargo test --workspace` gate passed in all three workspaces:
Keydeck 128 passed, 146 ignored; Values 61 passed, 71 ignored; and Letters
35 passed, 20 ignored. The ignored cases include the existing private
document fixtures, and no tests were disabled for this update.

Keydeck, Values and Letters can run directly in modern desktop and mobile browsers (WebGPU or WebGL2) as
pure static sites — no server-side backend or special `Cross-Origin-Opener-Policy` / `Cross-Origin-Embedder-Policy`
headers are required. Everything stays client-side in your browser.

Download a published browser bundle or build `Keydeck-web.zip`, `Values-web.zip`, `Letters-web.zip` (or `Bramble-Office-web.tar.gz`), unpack it,
and serve the folder with any static HTTP server (for example `python3 -m http.server 8080`). To keep initial
downloads fast, metric-matched Apple stand-in fonts (`fonts/matched/`) and Keydeck's extra themes (`themes/`)
are served alongside the `.wasm` bundle and fetched lazily on demand.

**Query parameters:**

- `?webgl` — force WebGL2 instead of WebGPU.
- `?host=parent` — enable the same-origin `<iframe>` `postMessage` bridge (see below).
- `?author=Name` — pre-fill the author name for comments/tracking (Values and Letters) without overwriting saved browser settings.
- `?fonts=<url>` — override the base URL for lazy-loaded `fonts/matched/*.ttf` assets (defaults to `./fonts/matched`).
- `?themes=<url>` — override the base URL for Keydeck's lazy-loaded `themes/*.key` assets (defaults to `./themes`).

**Embedding in an `<iframe>` (`?host=parent`):**

Host pages on the same origin can embed any of the three apps in an `<iframe>` with `?host=parent` and exchange
messages using each app's prefix (`keydeck`, `values`, or `letters`):

| Direction | Message `type` | Payload |
|---|---|---|
| iframe → host | `<app>:ready` | `{ version }` — WASM initialized and ready to receive a document |
| iframe → host | `<app>:failed` | `{ error }` — startup/graphics error |
| host → iframe | `<app>:open` | `{ name, bytes: ArrayBuffer \| Uint8Array }` — open a document in memory |
| iframe → host | `<app>:save` | `{ name, bytes: ArrayBuffer, saveAs: boolean }` — sent on Save / Save As / Export (`bytes` is transferred) |
| iframe → host | `<app>:dirty` | `{ dirty: boolean }` — unsaved changes state changed |
| host → iframe | `<app>:request` | `{ id, method, params }` — control-protocol calls (`engine.execute`, `engine.commands`, `document.inspect`) |
| iframe → host | `<app>:response` | `{ id, reply: { ok: true, result } \| { ok: false, error, commandRejected } }` — reply to `<app>:request` |

Supported `engine.execute` commands: `file.new` (`{ template? }`), `file.save` (`{ path?, keepSource? }`), `file.saveAs` (`{ path, keepSource? }`, supporting native `.key`/`.pptx`/`.numbers`/`.xlsx`/`.pages`/`.docx` plus PDF and document exports), `file.info`, and `ui.hostTheme` (`{ appearance: "light" | "dark" | "system" }` for session-only appearance). When a save command succeeds, `<app>:save` is always posted before `<app>:response`.

**Browser limitations:** Features that rely on external desktop programs or local networking are desktop-only
(movie/GIF export via `ffmpeg`, audio/screen recording, `yt-dlp` web video fetching, `pdflatex` equations in
Keydeck, live Yahoo stock quotes in Values, local printer spooling, and the Keydeck Remote LAN server).

## Building from source

The three apps share one engine for reading, drawing and writing iWork files, which lives in Keydeck's
folder. Values and Letters build against it by relative path, so keep the three folders side by side.

- `keynote-linux/`: **Keydeck** and the shared crates
  - `crates/kn-format`: iWork package and archive reading and writing (lossless round-trip)
  - `crates/kn-model`: documents, slides, text, tables, charts, shapes and undoable edits
  - `crates/kn-render`: drawing (tiny-skia, cosmic-text), animations and transitions
  - `crates/kn-ui`: the shared interface (themes, colour picker, chart panes, Content Hub, icons)
  - `crates/kn-app`: the `keydeck` desktop app (and `crates/kn-web` for WebAssembly)
- `numbers-linux/`: **Values** (`crates/nm-core`, `crates/nm-app` → `values`, `crates/nm-web` for WebAssembly)
- `pages-linux/`: **Letters** (`crates/pg-core`, `crates/pg-app` → `letters`, `crates/pg-web` for WebAssembly)
- `letters_mobile/`, `keydeck_mobile/`, `values_mobile/`: the Flutter Android apps, built on the same
  engines through each app's `ffi.rs` (keep them beside the three folders above)
- `notes-linux/`, `notes_mobile/`: **Bramble Notes** for the desktop and Android (in development)
- `calculator/`: **Bramble Calculator** (in development)
- `flatpak/`, `keynote-linux/tools/suite/flatpak`, `keynote-linux/tools/suite/snap`: packaging for Flatpak and the Snap Store

You need a recent stable Rust (`rustup`, edition 2024). On Linux you also need the windowing libraries'
headers (Debian or Ubuntu: `libxkbcommon-dev libwayland-dev libx11-dev libgtk-3-dev`).

```sh
cd keynote-linux && cargo build --release -p kn-app     # target/release/keydeck
cd numbers-linux && cargo build --release -p nm-app     # target/release/values
cd pages-linux   && cargo build --release -p pg-app     # target/release/letters
cd notes-linux   && cargo build --release -p nt-app     # target/release/bramble-notes
cd calculator    && cargo build --release -p calc-app   # target/release/calculator
```

To build the WebAssembly bundles (requires `rustup target add wasm32-unknown-unknown`,
[`trunk`](https://trunkrs.dev/), `wasm-bindgen-cli`, and optionally `wasm-opt` from Binaryen):

```sh
./tools/build-web.sh                              # builds dist/web/{keydeck,values,letters}
./tools/build-web.sh --package                    # also writes dist/*-web.zip and dist/Bramble-Office-web.tar.gz
./tools/build-web.sh --package-tag host-bridge-1  # writes single-root dist/{keydeck,values,letters}-web-<tag>.tar.gz + SHA-256
```

For interactive development with hot reload, run `trunk serve` inside `keynote-linux/crates/kn-web`
(port `8781`), `numbers-linux/crates/nm-web` (port `8782`), or `pages-linux/crates/pg-web` (port `8783`).

The Flutter Android apps build with `tool/build_engine.sh` then `flutter build apk` in their folders (they need
Flutter, the Android SDK and NDK and a JDK). `keynote-linux/tools/android/build-apk.sh` still builds the older
all-Rust APKs. Each folder has a `run.sh` that builds and starts its app; `packaging/` holds the scripts for Linux packages
and macOS app bundles. Every tagged version (`v*`) is built for all systems by
`.github/workflows/build.yml` and published under [Releases](https://github.com/bramble-apps/bramble-office/releases).

### Tests

```sh
cargo test --workspace     # in each of the three folders
```

Many tests compare against documents made in Keynote, Numbers and Pages. Those files are Apple-made and
aren't part of this repository, so those tests are reported as *ignored* here. Every other test runs.

## Credits

- Shapes: [Phosphor Icons](https://phosphoricons.com) (MIT).
- Theme photos: [Unsplash](https://unsplash.com/license) photographers, credited in
  `keynote-linux/crates/kn-app/data/themes/PHOTO-CREDITS.tsv`.
- Content Hub pictures: [Wikimedia Commons](https://commons.wikimedia.org) Featured pictures, each under its
  own free licence; the app keeps each picture's credit.
- Fonts: Carlito and Caladea (SIL Open Font License, `keynote-linux/crates/kn-render/fonts`) and DejaVu Sans
  (`keynote-linux/crates/kn-ui/data`).
- Patched copies of winit and smithay-client-toolkit (MIT / Apache-2.0, `keynote-linux/vendor`).

## Licence

Bramble Office is free software under the **GNU General Public License, version 3 only** (see `LICENSE`).

## Not affiliated with Apple

Bramble Office is an independent project. It is not affiliated with, endorsed by or sponsored by Apple Inc.
Apple, Keynote, Numbers, Pages and iWork are trademarks of Apple Inc.; Microsoft, PowerPoint, Excel and Word
are trademarks of Microsoft Corporation. The names are used only to say which file formats the apps work
with. Bramble Office contains no source code from Apple or Microsoft; file compatibility was built for
interoperability, by studying how documents are stored. The documents built into the apps as templates
were made in Apple's apps for their structure only, with every image and preview replaced by original or
openly licensed ones.
