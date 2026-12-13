# Architecture

Imu is a Tauri 2 desktop app: a Svelte 5 front end in WebView2, a small Rust back end, and the
Suwayomi manga server as a separate Java process.

```
┌──────────────────────── WebView2 (Svelte) ────────────────────────┐
│ Home · Library · Browse · Anime · TV & Movies · Extensions · Player│
└──┬───────────────┬──────────────────┬──────────────┬──────────────┘
   │ GraphQL/REST   │ HTTPS             │ Tauri commands │ <video> src
   ▼               ▼                  ▼              ▼
Suwayomi       Stremio addons      Rust back end   local stream servers
127.0.0.1:4567 (Cinemeta, …)       (lib.rs)        4569 torrents · 4570 audio fix
   │                                   │
   ▼                                   ▼
Mihon/Tachiyomi extensions          modules (models, ffmpeg) · SFW proxy 4568
```

## Processes and ports

| Port | What | Code |
|---|---|---|
| 1420 | Vite dev server (dev mode only) | `app/vite.config.js` |
| 4567 | Suwayomi-Server (manga), started by Imu with its bundled Java runtime (`runtime/jre` in the install), localhost only, web UI off | `lib.rs` `spawn_server` |
| 4568 | SFW proxy: serves a repo index with NSFW-rated extensions removed | `sfw.rs` |
| 4569 | Torrent stream server (token-protected) | `torrent.rs` |
| 4570 | Audio-fix server: ffmpeg output as fragmented MP4 (token-protected) | `audiofix.rs` |

These are the usual ports. Windows can reserve them (Hyper-V/WSL/Docker claim blocks of the dynamic
port range at boot, and some PCs start that range at 1024), so each falls back to the same port
+20000, then +30000, then any free port (`lib.rs` `listen`, `manga_port`). The UI gets the chosen
ports from the `ports` command, and SFW repos saved with an older filter port are moved to the new
one at startup (`api.fixStores`).

If something already listens on the manga port (for example a Suwayomi you run yourself), Imu's copy
fails to bind and exits, and the UI talks to the existing server.

## Front end

- **Navigation** (`nav.svelte.js`): one tab plus a stack of pushed pages (manga, reader, show,
  player). Pages stack as layers, so going back keeps scroll position and results.
- **Settings** (`settings.svelte.js`): one reactive object saved to `localStorage`, with defaults
  for everything (theme, focus, languages, upscaling, sort orders…).
- **Manga** (`api.js`): GraphQL queries against Suwayomi. Covers get a cache-busting suffix because
  manga ids can be reused when the server database is new.
- **Anime / TV & Movies** (`stremio.js`): the Stremio addon protocol
  (`<base>/<resource>/<type>/<id>.json`). Built-in addons come from `default-addons.json`, are put
  back if missing, and refresh their manifests in the background. Anime lists everything except
  Cinemeta; TV & Movies lists Cinemeta's series and movie catalogs.

## Playback pipeline

1. **Streams**: every enabled addon that serves streams for the item is asked; results are tagged
   with the addon name.
2. **Choosing**: streams are ranked by risk from their titles: undecodable audio (Dolby / DTS,
   only when the audio fix isn't installed), HEVC when the PC can't decode it, Dolby Vision without
   an HDR10 base. Among equally safe streams, HDR first on an HDR screen, SDR first otherwise.
3. **Torrents** (`torrent.rs`): `torrent_start` adds the magnet, picks the video file and returns
   a tokenised `http://127.0.0.1:4569/<token>/<id>` URL with Range support.
4. **Probe** (`audiofix.rs`, when the ffmpeg module is installed): ffmpeg reads the stream's
   header and reports every audio track (language, codec, title, Atmos), HDR transfer and duration.
   The track matching the preferred audio language is chosen; if it can't be decoded, playback
   goes straight to the audio fix.
5. **Audio fix**: `http://127.0.0.1:4570/<token>/fix?src=…&t=…&a=…` runs ffmpeg with the video
   copied and the chosen audio track converted to AAC, as fragmented MP4. ffmpeg starts at the
   keyframe at or before `t` with the file's own timestamps; the back end reads the real start time
   from the first fragment (`mdhd` timescale + `tfdt`) and the player aligns its timeline to it.
   Output is buffered in memory (up to 256 MB) so delivery never waits on conversion. Seeking or
   changing track restarts the conversion.
6. **Fallback**: four seconds into normal playback, a stream that has decoded no audio is
   converted (or, without the module, swapped for a safer stream).
7. **Badges**: HDR10 / HLG from the decoded frame's colour space (`VideoFrame.colorSpace`), then
   the probe, then the stream title; Dolby Atmos from the probe's chosen track, then the title.
8. **Upscaling** (`upscale.js`): optional WebGPU pass on every frame
   (`requestVideoFrameCallback` → compute shaders → canvas). Skipped for HDR and for sources above
   1080p.

## Upscaler

Both model families are SRVGGNetCompact networks (3×3 convolutions with PReLU, then a pixel
shuffle and a nearest-neighbour residual). `upscale.js` parses ONNX (AnimeJaNai) and PyTorch `.pth`
(Real-ESRGAN) weights, generates WGSL compute shaders with channels packed in `vec4` / weights in
`mat4x4` (f16 when available), and checks the GPU's speed with a timed dummy network. "Auto"
picks the model by source height and steps quality up or down to stay within the frame budget.

## Modules

`modules.rs` describes each optional download: URL, archive SHA-256, maximum size, and the kept
files with their own SHA-256. Installs unpack into a temporary folder and are swapped in only when
every file matches. Files are re-checked when read (models) or before first use (ffmpeg).
