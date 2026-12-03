# Security model

Imu handles untrusted input: torrents, third-party addons, extension repositories and downloaded
programs. These are the rules each part follows.

## Torrents (`torrent.rs`)

- Nothing runs until a torrent stream is picked; the engine shuts down when idle (10 minutes).
- Download only: uploading is compiled out (`disable-upload`), no listening port, no UPnP, no local
  peer discovery, nothing persisted (no session file, DHT state or resume data).
- Only the chosen video file is downloaded, into a private cache folder that is wiped when playback
  stops, after 5 hours at the latest, and on every app start and exit.
- Torrents with file names that could escape that folder or that are special to Windows (`CON`,
  `NUL`, …) are refused before anything touches the disk.
- Files are never opened or run. Their bytes only reach the `<video>` element through a
  127.0.0.1-only server whose URLs carry a random per-launch token.

## Optional modules (`modules.rs`)

- Fixed HTTPS URLs, a pinned SHA-256 for the archive and for every kept file, and a size cap.
- Only the listed files are extracted, by their own names (never paths from the archive).
- Unpacking happens in a temporary folder that replaces the old one only when everything matches.
- Model files are re-checked on every read; the ffmpeg program before its first use in a session.
  A changed file is refused with "reinstall the module".

## Audio fix (`audiofix.rs`)

- ffmpeg is the pinned module, started directly (no shell) and without a window.
- Sources must be `http://` or `https://` URLs without control characters, and ffmpeg gets a
  protocol whitelist (`http,https,tcp,tls`), so it can't read local files.
- Output goes straight to the player; nothing is written to disk.
- One conversion at a time. It stops when the player lets go of it, when another starts, and when
  Imu exits.
- The server listens on 127.0.0.1 only and needs a random per-launch token in the URL.

## Manga server and repositories

- Suwayomi is bound to 127.0.0.1 with its web UI off.
- Imu ships with no extension repository. The optional NSFW filter (`sfw.rs`) serves a repository's
  index with NSFW-rated extensions removed. It only fetches `https://` URLs, so it can't be used to
  reach other local services.

## Addons

- Addons are plain HTTPS JSON. Imu ships with metadata/subtitle addons only (Cinemeta,
  Animes' season, OpenSubtitles v3); stream addons are added by the user.
- Debrid API keys entered in the Torrentio **Configure** panel are stored in the WebView's
  `localStorage` on this PC and are only sent to Torrentio, as part of its addon URL.

## WebView

- The browser context menu is disabled outside text fields; dev builds allow it with Shift held.
- `additionalBrowserArgs` turns off Edge's SmartScreen and out-of-process UI features and enables
  audio-track selection (`AudioVideoTracks`).
