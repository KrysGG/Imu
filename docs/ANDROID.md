# Imu for Android

One sideloaded APK for manga, anime, TV and movies that replaces Mihon on the phone. Same Svelte
UI and Rust core as desktop (Tauri 2), shipped like desktop: no repos or stream addons built in.
No AI upscaling. The target phone is a foldable, so folding is a first-class case, not an extra.

Foldchiyomi v1.8.2 (https://github.com/GarrettKK/Foldchiyomi, Apache-2.0, a foldable-first Mihon
fork) is the reference for fold handling, the reader and the extension loader. Anything taken from
it keeps its credit in the code and here.

## What Foldchiyomi does (read at v1.8.2)

- **Folded vs unfolded** is one rule: the reader's own width is at least 600dp (Android's
  phone/tablet line) = unfolded, show two pages; narrower = cover screen, one page. It reads the
  live surface width, because folding doesn't always recreate the activity
  (`WebGpuViewer.isDualPageMode`, `UNFOLDED_MIN_WIDTH_DP`). No hinge masking: a Fold's inner screen
  is seamless, so `FoldingFeature` isn't used for layout.
- **Spreads**: a page wider than tall is a spread already and stands alone; two pages pair only if
  their aspect ratios are within 0.1; the first page of a chapter may be a lone cover, so a
  per-chapter "shift spread" toggle re-pairs by one page. Right-to-left mirrors the order.
- **Cover on the cover screen** (Android 14 dual-screen mode, Fold5+/Pixel Fold): optional.
- **Extension loader** (`extension/util/ExtensionLoader.kt`): an extension is an APK with the
  `tachiyomi.extension` feature; metadata `tachiyomi.extension.class` (`;`-separated, `.`-relative
  to the package) or `.factory`, `tachiyomix.extensionLib` must be 1.4 or 1.6, NSFW flag
  `tachiyomi.extension.nsfw`. Classes load through a `ChildFirstPathClassLoader` over the APK, each
  class is a `Source` or a `SourceFactory`. Shared (installed) and private (copied into
  `files/exts`) extensions both work; signatures are checked against trusted ones.

## Phase 1: Android shell + touch/foldable layout (done)

- Tauri 2 Android project (`app/src-tauri/gen/android`), debug APK builds.
- `app/src/lib/platform.js` `android` flag; desktop-only parts off on Android:
  - AI upscaling: Player's Enhance menu and Settings → Modules hidden.
  - ffmpeg audio fix and every module: `modules::install` refuses on Android, so nothing is
    downloaded and `audio_fix_base` errors (the player then plays streams as-is).
  - Suwayomi/Java: `spawn_server` is `#[cfg(desktop)]`; phase 3's backend stands in for it.
- Layout: no title bar on Android (safe-area insets instead); under 600px wide (cover screen) the
  sidebar becomes a bottom tab bar and page headers wrap; bigger touch targets and always-visible
  hover controls on touch screens (phones, Tab S9 Ultra). Wide screens keep the desktop layout.
- Reader: under 600dp one page with the page curl; 600dp and up (unfolded) a two-page spread,
  re-laid out live when folding; wide pages stand alone. The spread is drawn as one image; dragging
  turns its outer page over at the spine like a book, the back showing the next spread's facing page.

Left for later: per-chapter spread shift, the cover-screen cover.

## Phase 2: video (Media3) + torrents

- A small Tauri Android plugin (Kotlin) wrapping Media3/ExoPlayer: HLS, DASH, MP4/MKV, every audio
  codec the phone has (AC3/EAC3/DTS where the hardware has them; FFmpeg extension not needed for
  the formats the desktop audio fix exists for). Imu's own controls stay in Svelte, drawn over a
  native `SurfaceView` behind a transparent WebView; commands (`play`, `seek`, `tracks`) go over
  the plugin, position/state come back as events.
- Subtitles: keep Imu's own parser (`subs.js`) and draw them in the WebView, as on desktop.
- Torrents: `librqbit` already builds for `aarch64-linux-android`; its localhost HTTP stream feeds
  Media3 unchanged. Cache in the app cache dir; stop on background unless playing.
- Fold: video letterboxes on the cover screen, fills the inner screen; tabletop posture
  (`FoldingFeature.HALF_OPENED`, horizontal hinge) puts video on top, controls below.

## Phase 3: manga backend on the phone (first cut done)

- `gen/android/app/src/main/java/com/imu/reader/manga/`: `MangaServer` (NanoHTTPD on 127.0.0.1,
  random port, per-launch token), `Extensions` (loader, credit above), `Store` (library as one JSON
  file, written atomically).
- Not GraphQL: api.js sends each call by name (`/rpc/<name>`, JSON args) and gets the same shapes
  the GraphQL version returns, so every Svelte page works unchanged. Far less code than a GraphQL
  server for ~20 fixed queries.
- Mihon's `source-api` and the network helpers extensions need (`eu.kanade.tachiyomi.*`, Apache-2.0)
  are vendored as-is, minus Compose/Metro; `NetworkHelper` is cut down. Extensions lib 1.4 to 1.6.
- Extensions install privately (`files/exts`, read-only). An APK must be signed with its repo's
  `signingKeyFingerprint` (repo.json) when the repo publishes one, and updates with the first key.
- Covers and pages are proxied through the backend with the source's own client and headers.
- Cloudflare challenges are solved in a hidden WebView (Mihon's CloudflareInterceptor).
- Not yet: source filters and settings
  screens, the server-side Settings (update interval, auto-download), downloads.

## Phase 4: Mihon import, downloads, background updates

- `.tachibk` import (gzip + protobuf, Mihon's backup schema): library, categories, chapters read,
  history, tracking where supported, extension repos.
- Chapter downloads (CBZ, as desktop's `downloadAsCbz`) with WorkManager, resumable.
- Background library updates with WorkManager and a notification per new chapter batch.
- Then: spread shift, cover-on-cover-screen, Android 14 dual-screen.

## Building

Needs, once: Android SDK (platform 36, build-tools, platform-tools, cmdline-tools), the NDK, JDK
17+, Rust targets `aarch64-linux-android` (plus `armv7-linux-androideabi`, `i686-linux-android`,
`x86_64-linux-android` for a universal APK), and `ANDROID_HOME` / `NDK_HOME` set.

```powershell
cd app
npx tauri android build --debug --apk --target aarch64
```

The APK lands in `app/src-tauri/gen/android/app/build/outputs/apk/`.

## Releases and updates

Every push to `main` runs `.github/workflows/release.yml`: it builds a signed release APK and
publishes it as GitHub release `v<major>.<minor>.<run number>`. On launch the app asks GitHub for
the latest release (`app/src/lib/update.js`); when it is newer, a banner offers the download and
Android installs it over the old version, keeping the library.

- Signing: release builds read the key from `~/.imu/keystore.properties` locally, or from the
  `IMU_KEYSTORE*` environment variables in CI (repo secrets `IMU_KEYSTORE_B64`,
  `IMU_KEYSTORE_PASSWORD`, `IMU_KEY_ALIAS`). Neither the key nor its password is in the repo.
- Android only installs an update signed with the same key as the installed app: keep the
  keystore backed up. A new key means uninstalling, which wipes the app's data.
- Local release build: `npx tauri android build --apk --target aarch64` (no `--debug`).
