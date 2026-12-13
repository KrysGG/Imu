<p align="center">
  <img src="app/src-tauri/icons/128x128@2x.png" width="128" alt="Imu icon">
</p>
<h1 align="center">Imu</h1>

Imu is a Windows app for reading manga and watching anime, TV shows and movies in one place.

- **Manga** runs on [Suwayomi-Server](https://github.com/Suwayomi/Suwayomi-Server), which loads
  Mihon/Tachiyomi extensions on the PC. Imu adds its own library, browser and a page-curl reader.
- **Anime, TV & Movies** use [Stremio addons](https://github.com/Stremio/stremio-addon-sdk/blob/master/docs/protocol.md)
  for catalogs, details, streams and subtitles, with Imu's own video player.

It is built with [Tauri 2](https://tauri.app) (Rust) and [SvelteKit](https://svelte.dev) (Svelte 5).

> Imu doesn't host or provide any content. It ships with no extension repositories and no stream
> addons; users add their own sources and are responsible for them.

## Contents

- [Features](#features)
- [Getting started](#getting-started)
- [Building an installer](#building-an-installer)
- [Project layout](#project-layout)
- [Where data lives](#where-data-lives)
- [Optional modules](#optional-modules)
- [Tests](#tests)
- [More documentation](#more-documentation)
- [Credits and licences](#credits-and-licences)

## Features

**General**
- First-launch setup: pick your main focus (Anime, TV shows or Movies) and whether to show anime at all.
- Home: recent activity (Continue, with a remove button per item), new anime, new TV shows and new movies.
- Collapsible sidebar (Ctrl+B), themes (System, Dark, Light, Pure black) and accent colours.

**Manga**
- Library with Recent, Reading and Backlog shelves, unread badges and library updates.
- Browse sources, search, and manage extensions and repositories (with an optional NSFW filter).
- Reader: page curl (right-to-left or left-to-right) or long strip for webtoons.

**Anime, TV & Movies**
- Built-in addons: Cinemeta (TV and movie catalogs and details), Animes' season (anime catalogs)
  and OpenSubtitles v3 (subtitles). They can be switched off but not removed.
- Any Stremio addon can be added by its manifest URL. Torrentio-style addons get a **Configure**
  panel for debrid services (Real-Debrid, AllDebrid, Premiumize and others).
- Episode lists with season picker, sort order and watched progress; resume where you left off.

**Player**
- Direct links, HLS and torrents (through a sandboxed engine, desktop only).
- Separate Audio (dub / original) and Subtitles menus; preferred languages are remembered.
- Picks the stream most likely to play: avoids audio and video formats the player can't decode,
  and prefers HDR on HDR screens.
- HDR10 / HLG and Dolby Atmos badges, based on what the video actually contains.
- Optional AI upscaling for anime (WebGPU) and an optional audio fix for Dolby / DTS audio
  (see [Optional modules](#optional-modules)).
- Keys: Space/K play-pause, ←/→ seek 10 s, ↑/↓ volume, M mute, F fullscreen, N next episode,
  S skip intro, U toggle upscaling, hold C to compare with the original.

## Getting started

Requirements:
- Windows 10 or 11 (WebView2 is built in)
- [Node.js](https://nodejs.org) 22 or newer
- [Rust](https://rustup.rs) (stable) with the MSVC toolchain
- [JDK 21](https://adoptium.net) on `PATH`, to build the Java runtime Imu bundles for the manga server
  (users of the installer need no Java)

```powershell
git clone https://github.com/KrysGG/Imu.git
cd Imu
powershell -ExecutionPolicy Bypass -File tools\get-server.ps1   # server jar + bundled Java runtime
cd app
npm install
npm run tauri dev
```

Or double-click **`Launch Imu.cmd`** in the project root: it fetches the server jar and installs
dependencies on first run, then starts Imu in dev mode.

The UI also opens in a normal browser at `http://localhost:1420` while dev mode runs, which is handy
for layout work. Desktop-only parts (torrents, modules, the audio fix) are disabled there.

### Build output location

Rust build output is large. To keep it out of a synced folder (such as OneDrive), create
`app/src-tauri/.cargo/config.toml` (ignored by git) with your own path:

```toml
[build]
target-dir = "C:/Users/<you>/AppData/Local/imu-build/target"
```

Without it, output goes to `app/src-tauri/target`.

## Building an installer

```powershell
cd app
npm run tauri build -- --bundles nsis
```

The installer is written to `<target-dir>/release/bundle/nsis/Imu_<version>_x64-setup.exe`. Bump the
version in `app/src-tauri/tauri.conf.json` (and `Cargo.toml`, `package.json`) for each release.

The installer carries its own trimmed Java runtime (built into `server/jre` by `tools\get-server.ps1`),
so installed copies need no Java. Run that script before building.

## Project layout

```
Imu/
├─ Launch Imu.cmd           start Imu in dev mode
├─ tools/
│  ├─ get-server.ps1        download + verify the Suwayomi-Server jar
│  ├─ clean_repo.py         strip NSFW entries from a repo index (offline helper)
│  └─ pbdump.py             protobuf dump helper used by clean_repo.py
├─ server/                  the server jar goes here (not in git)
├─ docs/                    architecture and security notes
└─ app/
   ├─ src/                  Svelte front end
   │  ├─ routes/+page.svelte    window frame, sidebar, routing, first-launch setup
   │  └─ lib/
   │     ├─ api.js              Suwayomi GraphQL client
   │     ├─ stremio.js          Stremio addon client, built-in addons, watch history
   │     ├─ settings.svelte.js  preferences (localStorage) and defaults
   │     ├─ nav.svelte.js       tab + page stack navigation
   │     ├─ Home / Library / Browse / Source / Manga / Reader / Extensions (manga screens)
   │     ├─ Anime.svelte        Anime and TV & Movies catalogs, addon management
   │     ├─ Show.svelte         series / movie details and episodes
   │     ├─ Player.svelte       video player
   │     ├─ upscale.js          WebGPU upscaler (model parsing, shaders, GPU check)
   │     ├─ curl.js             page-curl geometry
   │     ├─ subs.js             subtitle parsing (SRT / WebVTT; styling stripped)
   │     └─ default-addons.json snapshots of the built-in addon manifests
   └─ src-tauri/            Rust back end
      ├─ tauri.conf.json        window, bundle and WebView settings
      └─ src/
         ├─ lib.rs              app setup, Suwayomi process, Tauri commands
         ├─ torrent.rs          sandboxed torrent streaming (port 4569)
         ├─ audiofix.rs         ffmpeg audio conversion + stream probe (port 4570)
         ├─ modules.rs          pinned, checksum-verified optional downloads
         └─ sfw.rs              NSFW-filtering proxy for repo indexes (port 4568)
```

## Where data lives

| What | Where |
|---|---|
| Manga library, extensions, server settings | `%LOCALAPPDATA%\com.imu.reader\suwayomi` |
| Optional modules (upscaling models, ffmpeg) | `%LOCALAPPDATA%\com.imu.reader\modules` |
| Temporary torrent data (wiped on stop, exit and start) | `%LOCALAPPDATA%\com.imu.reader\stream-cache` (app cache dir) |
| App preferences, addons, watch progress | WebView `localStorage` |

Drop folders of images into the server's `local` folder to read them through the **Local source**.

## Optional modules

Installed from **Settings → Modules**. Every download is pinned to a fixed URL and SHA-256, only the
listed files are kept, and files are re-checked before use.

| Module | What it does | Licence |
|---|---|---|
| AI upscaling · Smooth (Real-ESRGAN AnimeVideo v3) | 4× upscaling for old, low-resolution anime | BSD-3-Clause |
| AI upscaling · Sharp & HD (AnimeJaNai V3) | 2× upscaling for 720p–1080p anime | CC BY-NC-SA 4.0 (non-commercial) |
| Audio fix (ffmpeg 9.1, Gyan's Windows build) | Converts Dolby Digital / E-AC-3 / DTS / TrueHD audio to AAC while playing | GPL-3.0, downloaded from upstream and run as a separate program |

Because of the AnimeJaNai licence, Imu must not be sold or charged for while it offers that module.

## Tests

```powershell
cd app
npm run check                      # Svelte / type checks
node --test src/lib/curl.test.js   # page-curl geometry
node --test src/lib/subs.test.js   # subtitle parsing
cd src-tauri
cargo test --lib                   # Rust unit tests
cargo test --lib -- --ignored      # live tests (download modules, real torrent)
```

## More documentation

- [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md): how the pieces talk to each other, ports, and the
  playback pipeline.
- [docs/SECURITY.md](docs/SECURITY.md): the safety model for torrents, modules, ffmpeg and the
  local servers.

## Credits and licences

- [Suwayomi-Server](https://github.com/Suwayomi/Suwayomi-Server): MPL-2.0.
- Page curl: from [Foldchiyomi](https://github.com/GarrettKK/Foldchiyomi) (`webgpuviewer`
  TransitionCurl, MIT); Foldchiyomi is Apache-2.0.
- [librqbit](https://github.com/ikatson/rqbit) (torrent engine): Apache-2.0.
- [hls.js](https://github.com/video-dev/hls.js): Apache-2.0.
- Upscaling models and ffmpeg: see [Optional modules](#optional-modules).
- Built-in addons: Cinemeta and OpenSubtitles v3 by Stremio; Animes' season by victorgveloso.

Imu's own code: all rights reserved. The source is published for reference; no licence is granted.
