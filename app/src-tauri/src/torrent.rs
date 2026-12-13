//! Sandboxed torrent streaming for the Anime player.
//!
//! Safety model (torrents are untrusted input):
//! - Nothing runs until a torrent stream is picked; the engine shuts down again when idle.
//! - Download only: uploading is disabled, no listening port, no UPnP, no local peer discovery,
//!   nothing persisted (no session file, no DHT state, no resume data).
//! - Only the one chosen video file is downloaded, into a private cache folder that is wiped when
//!   playback stops, after 5 hours at the latest, and on every app start and exit.
//! - Torrents with file names that could escape that folder or mean something special to Windows
//!   are refused before anything touches the disk. librqbit itself already rejects "..".
//! - Files are never opened or run: their bytes only go to the player's <video> element, through
//!   a 127.0.0.1-only server whose URLs carry a random per-launch token.

use std::io::{Read, SeekFrom};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use librqbit::api::TorrentIdOrHash;
use librqbit::{
    AddTorrent, AddTorrentOptions, AddTorrentResponse, DhtSessionConfig, ManagedTorrent, Session,
    SessionOptions,
};
use tauri::async_runtime::block_on;
use tokio::io::{AsyncReadExt, AsyncSeekExt};

#[cfg(not(test))]
pub const PORT: u16 = 4569;
#[cfg(test)] // so tests can run beside the running app
pub const PORT: u16 = 4579;
const MAX_AGE: Duration = Duration::from_secs(5 * 60 * 60);
const IDLE_SHUTDOWN: Duration = Duration::from_secs(10 * 60);
const METADATA_TIMEOUT: Duration = Duration::from_secs(90);
/// Formats the player can decode. MKV is served as WebM, which Chromium plays if the codecs fit.
const VIDEO: &[(&str, &str)] = &[
    ("mp4", "video/mp4"),
    ("m4v", "video/mp4"),
    ("mov", "video/mp4"),
    ("webm", "video/webm"),
    ("mkv", "video/webm"),
];
const SUPERSEDED: &str = "superseded by another stream";

struct Playing {
    id: u64,
    torrent: Arc<ManagedTorrent>,
    file: usize,
    mime: &'static str,
    started: Instant,
}

pub struct Torrents {
    dir: PathBuf,
    token: String,
    port: u16,
    generation: AtomicU64,
    session: tokio::sync::Mutex<Option<Arc<Session>>>,
    playing: Mutex<Option<Playing>>,
    idle_since: Mutex<Instant>,
}

#[derive(serde::Serialize)]
pub struct Started {
    id: u64,
    url: String,
    name: String,
    size: u64,
}

#[derive(serde::Serialize)]
pub struct Status {
    downloaded: u64,
    size: u64,
    mbps: f64,
}

impl Torrents {
    /// `dir` is wiped now (leftovers from a crash) and whenever playback ends.
    pub fn new(dir: PathBuf) -> Arc<Self> {
        let _ = std::fs::remove_dir_all(&dir);
        let mut key = [0u8; 16];
        getrandom::fill(&mut key).expect("OS random number generator");
        let listening = crate::listen(PORT);
        let this = Arc::new(Self {
            dir,
            token: key.iter().map(|b| format!("{b:02x}")).collect(),
            port: listening.as_ref().map_or(PORT, |l| l.1),
            generation: AtomicU64::new(0),
            session: Default::default(),
            playing: Mutex::new(None),
            idle_since: Mutex::new(Instant::now()),
        });
        match listening {
            Some((server, _)) => {
                let t = this.clone();
                std::thread::spawn(move || serve(server, t));
            }
            None => eprintln!("torrent stream: no free port"),
        }
        let t = this.clone();
        std::thread::spawn(move || loop {
            std::thread::sleep(Duration::from_secs(60));
            block_on(t.sweep());
        });
        this
    }

    pub async fn start(
        &self,
        info_hash: &str,
        file_idx: Option<usize>,
        trackers: &[String],
    ) -> Result<Started, String> {
        let hash = info_hash.to_ascii_lowercase();
        if hash.len() != 40 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("not a valid torrent hash".into());
        }
        let my = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        let current = || self.generation.load(Ordering::SeqCst) == my;
        self.stop(None).await;

        let session = self.session().await?;
        let mut magnet = format!("magnet:?xt=urn:btih:{hash}");
        for t in trackers
            .iter()
            .filter(|t| ["udp://", "http://", "https://"].iter().any(|p| t.starts_with(p)))
            .take(40)
        {
            magnet.push_str("&tr=");
            magnet.push_str(&encode(t));
        }

        // 1. Metadata only, so the file list can be checked before anything is written.
        let listed = tokio::time::timeout(
            METADATA_TIMEOUT,
            session.add_torrent(
                AddTorrent::from_url(magnet),
                Some(AddTorrentOptions { list_only: true, ..Default::default() }),
            ),
        )
        .await
        .map_err(|_| "no peers answered; this torrent may be dead".to_string())?
        .map_err(|e| e.to_string())?;
        let AddTorrentResponse::ListOnly(listed) = listed else {
            return Err("unexpected response while reading the torrent".into());
        };
        let files: Vec<(String, u64)> = listed
            .info
            .iter_file_details()
            .map(|d| {
                if d.symlink_path.is_some() {
                    return Err("this torrent contains a symlink; refused".to_string());
                }
                let parts = d.filename.to_vec();
                if let Some(bad) = parts.iter().find(|p| !safe_component(p)) {
                    return Err(format!("unsafe file name in torrent ({bad:?}); refused"));
                }
                Ok((parts.join("/"), d.len))
            })
            .collect::<Result<_, _>>()?;
        let (file, mime) = pick(&files, file_idx)?;
        if !current() {
            return Err(SUPERSEDED.into());
        }

        // 2. Download just that file, pieces fetched in the order the player reads them.
        let out = self.dir.join(&hash);
        let added = session
            .add_torrent(
                AddTorrent::from_bytes(listed.torrent_bytes),
                Some(AddTorrentOptions {
                    only_files: Some(vec![file]),
                    overwrite: true,
                    output_folder: Some(out.to_string_lossy().into_owned()),
                    ..Default::default()
                }),
            )
            .await
            .map_err(|e| e.to_string())?;
        let torrent = added.into_handle().ok_or("the torrent could not be started")?;
        let new = Playing { id: my, torrent, file, mime, started: Instant::now() };
        if !current() {
            self.remove(new).await;
            return Err(SUPERSEDED.into());
        }
        let old = self.playing.lock().unwrap().replace(new);
        if let Some(old) = old {
            self.remove(old).await;
        }
        Ok(Started {
            id: my,
            url: format!("http://127.0.0.1:{}/{}/{my}", self.port, self.token),
            name: files[file].0.clone(),
            size: files[file].1,
        })
    }

    /// Stops and deletes the stream; with `id`, only if that stream is still the current one.
    pub async fn stop(&self, id: Option<u64>) {
        let taken = {
            let mut p = self.playing.lock().unwrap();
            if id.is_some_and(|id| p.as_ref().is_some_and(|x| x.id != id)) {
                return;
            }
            p.take()
        };
        if let Some(p) = taken {
            self.remove(p).await;
        }
        *self.idle_since.lock().unwrap() = Instant::now();
    }

    pub fn status(&self, id: u64) -> Option<Status> {
        let p = self.playing.lock().unwrap();
        let p = p.as_ref().filter(|p| p.id == id)?;
        let s = p.torrent.stats();
        Some(Status {
            downloaded: s.progress_bytes,
            size: s.total_bytes,
            mbps: s.live.map_or(0.0, |l| l.download_speed.mbps),
        })
    }

    /// Everything off and deleted (app exit).
    pub async fn shutdown(&self) {
        self.stop(None).await;
        if let Some(s) = self.session.lock().await.take() {
            s.stop().await;
        }
        let _ = std::fs::remove_dir_all(&self.dir);
    }

    async fn remove(&self, p: Playing) {
        if let Some(s) = self.session.lock().await.as_ref() {
            let _ = s.delete(TorrentIdOrHash::Id(p.torrent.id()), true).await;
        }
        let _ = std::fs::remove_dir_all(self.dir.join(p.torrent.info_hash().as_string()));
    }

    async fn session(&self) -> Result<Arc<Session>, String> {
        let mut s = self.session.lock().await;
        if let Some(s) = s.as_ref() {
            return Ok(s.clone());
        }
        std::fs::create_dir_all(&self.dir).map_err(|e| e.to_string())?;
        let new = Session::new_with_opts(
            self.dir.clone(),
            SessionOptions {
                dht: Some(DhtSessionConfig { persistence: None, ..Default::default() }),
                persistence: None,
                fastresume: false,
                listen: None, // no incoming connections
                disable_upload: true,
                disable_local_service_discovery: true,
                peer_limit: Some(80),
                ..Default::default()
            },
        )
        .await
        .map_err(|e| e.to_string())?;
        *s = Some(new.clone());
        Ok(new)
    }

    async fn sweep(&self) {
        let expired = self.playing.lock().unwrap().as_ref().is_some_and(|p| p.started.elapsed() > MAX_AGE);
        if expired {
            self.stop(None).await;
        }
        let idle = self.playing.lock().unwrap().is_none()
            && self.idle_since.lock().unwrap().elapsed() > IDLE_SHUTDOWN;
        if idle {
            if let Some(s) = self.session.lock().await.take() {
                s.stop().await;
                let _ = std::fs::remove_dir_all(&self.dir);
            }
        }
    }
}

/// The requested file if it's a video, else the biggest video in the torrent.
fn pick(files: &[(String, u64)], wanted: Option<usize>) -> Result<(usize, &'static str), String> {
    let video = |name: &str| {
        let ext = name.rsplit_once('.')?.1.to_ascii_lowercase();
        VIDEO.iter().find(|(e, _)| *e == ext).map(|(_, m)| *m)
    };
    if let Some(i) = wanted.filter(|&i| i < files.len()) {
        return video(&files[i].0)
            .map(|m| (i, m))
            .ok_or_else(|| format!("{} is not a video format the player supports", files[i].0));
    }
    files
        .iter()
        .enumerate()
        .filter_map(|(i, (n, len))| video(n).map(|m| (i, m, *len)))
        .max_by_key(|x| x.2)
        .map(|(i, m, _)| (i, m))
        .ok_or_else(|| "no playable video in this torrent".into())
}

/// A path component that stays a plain name inside our folder on Windows.
fn safe_component(c: &str) -> bool {
    const RESERVED: &[&str] = &["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"];
    let stem = c.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
    let numbered = (stem.starts_with("COM") || stem.starts_with("LPT"))
        && stem.len() == 4
        && stem.as_bytes()[3].is_ascii_digit();
    !c.is_empty()
        && c != "."
        && c != ".."
        && !c.ends_with(['.', ' '])
        && !c.chars().any(|ch| ch.is_control() || r#"<>:"/\|?*"#.contains(ch))
        && !RESERVED.contains(&stem.as_str())
        && !numbered
}

fn encode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// GET /<token>/<stream id> with Range support, for the <video> element.
fn serve(server: tiny_http::Server, t: Arc<Torrents>) {
    for req in server.incoming_requests() {
        let t = t.clone();
        // One thread per request: the player keeps one long read open and seeks with others.
        std::thread::spawn(move || {
            let res = respond(&t, &req);
            let _ = match res {
                Some(r) => req.respond(r),
                None => req.respond(tiny_http::Response::empty(404)),
            };
        });
    }
}

type Body = tiny_http::Response<Box<dyn Read + Send>>;

fn respond(t: &Torrents, req: &tiny_http::Request) -> Option<Body> {
    let id: u64 = req.url().strip_prefix(&format!("/{}/", t.token))?.parse().ok()?;
    if !matches!(req.method(), tiny_http::Method::Get | tiny_http::Method::Head) {
        return None;
    }
    let (torrent, file, mime) = {
        let p = t.playing.lock().unwrap();
        let p = p.as_ref().filter(|p| p.id == id)?;
        (p.torrent.clone(), p.file, p.mime)
    };
    let mut stream = block_on(torrent.stream(file)).ok()?;
    let len = stream.len();
    let range = req
        .headers()
        .iter()
        .find(|h| h.field.equiv("Range"))
        .and_then(|h| parse_range(h.value.as_str(), len));
    let (start, end) = range.unwrap_or((0, len.saturating_sub(1)));
    if len > 0 && (start >= len || start > end) {
        let h = format!("Content-Range: bytes */{len}").parse::<tiny_http::Header>().ok()?;
        return Some(tiny_http::Response::new(416.into(), vec![h], Box::new(std::io::empty()), Some(0), None));
    }
    block_on(stream.seek(SeekFrom::Start(start))).ok()?;
    let n = if len == 0 { 0 } else { end - start + 1 };
    let mut headers = vec![
        format!("Content-Type: {mime}"),
        "Accept-Ranges: bytes".into(),
        "Cache-Control: no-store".into(),
        // The player reads frames back for upscaling, which needs a CORS-clean video.
        // The per-launch token in the URL stays the access check.
        "Access-Control-Allow-Origin: *".into(),
    ];
    if range.is_some() {
        headers.push(format!("Content-Range: bytes {start}-{end}/{len}"));
    }
    let body: Box<dyn Read + Send> = Box::new(Blocking { stream, left: n });
    Some(tiny_http::Response::new(
        if range.is_some() { 206 } else { 200 }.into(),
        headers.iter().filter_map(|h| h.parse().ok()).collect(),
        body,
        Some(n as usize),
        None,
    ))
}

/// "bytes=a-b" / "bytes=a-" / "bytes=-n" to an inclusive range within `len`.
fn parse_range(v: &str, len: u64) -> Option<(u64, u64)> {
    let (a, b) = v.strip_prefix("bytes=")?.split(',').next()?.split_once('-')?;
    let last = len.checked_sub(1)?;
    match (a.trim(), b.trim()) {
        ("", n) => {
            let n: u64 = n.parse().ok()?;
            Some((len.saturating_sub(n), last))
        }
        (a, "") => Some((a.parse().ok()?, last)),
        (a, b) => Some((a.parse().ok()?, b.parse::<u64>().ok()?.min(last))),
    }
}

/// The torrent's async file stream as the blocking reader tiny_http wants. Reads wait for the
/// pieces to arrive; librqbit prioritises the pieces just ahead of the read position.
struct Blocking<S> {
    stream: S,
    left: u64,
}

impl<S: tokio::io::AsyncRead + Unpin> Read for Blocking<S> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.left == 0 {
            return Ok(0);
        }
        let k = buf.len().min(self.left.min(usize::MAX as u64) as usize);
        let n = block_on(self.stream.read(&mut buf[..k]))?;
        self.left -= n as u64;
        Ok(n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_unsafe_names_are_refused() {
        for bad in ["C:", "a:b.mkv", "CON", "con.txt", "COM1.mkv", "lpt9", "x.", "x ", "..", "a\\b", "a\u{1}"] {
            assert!(!safe_component(bad), "{bad:?} should be refused");
        }
        for ok in ["[Group] Show - 01 (1080p).mkv", "Season 1", "console.mp4", "COM10.mp4", "Re Zero.mkv"] {
            assert!(safe_component(ok), "{ok:?} should be allowed");
        }
    }

    #[test]
    fn picks_requested_or_biggest_video() {
        let f = |v: &[(&str, u64)]| v.iter().map(|(n, l)| (n.to_string(), *l)).collect::<Vec<_>>();
        let files = f(&[("a.nfo", 9), ("ep1.mkv", 500), ("ep2.MP4", 700), ("setup.exe", 999)]);
        assert_eq!(pick(&files, None).unwrap(), (2, "video/mp4"));
        assert_eq!(pick(&files, Some(1)).unwrap(), (1, "video/webm"));
        assert!(pick(&files, Some(3)).is_err(), "never serve a non-video file");
        assert!(pick(&f(&[("x.exe", 1)]), None).is_err());
    }

    /// Live check against Sintel (Blender Foundation, CC BY 3.0): stream a range, then clean up.
    /// cargo test --lib torrent::tests::live -- --ignored --nocapture
    #[test]
    #[ignore = "needs the internet and peers"]
    fn live() {
        let dir = std::env::temp_dir().join("imu-torrent-live-test");
        let t = Torrents::new(dir.clone());
        let trackers = ["udp://tracker.opentrackr.org:1337/announce", "udp://open.demonii.com:1337/announce"]
            .map(String::from);
        let s = block_on(t.start("08ada5a7a6183aae1e09d831df6748d566095a10", None, &trackers)).unwrap();
        println!("streaming {} ({} MB) at {}", s.name, s.size >> 20, s.url);
        assert!(s.name.ends_with(".mp4"));
        assert!(dir.exists());

        let res = ureq::get(&s.url).set("Range", "bytes=0-65535").call().unwrap();
        assert_eq!(res.status(), 206);
        assert_eq!(res.header("Content-Type"), Some("video/mp4"));
        let mut head = Vec::new();
        res.into_reader().read_to_end(&mut head).unwrap();
        assert_eq!(head.len(), 65536);
        assert_eq!(&head[4..8], b"ftyp", "an MP4 file starts with an ftyp box");

        let wrong = format!("http://127.0.0.1:{}/{}/{}", t.port, "0".repeat(32), s.id);
        assert!(ureq::get(&wrong).call().is_err(), "a wrong token must get nothing");

        block_on(t.stop(Some(s.id)));
        assert!(ureq::get(&s.url).call().is_err(), "stopped stream is gone");
        assert!(!dir.join("08ada5a7a6183aae1e09d831df6748d566095a10").exists(), "files deleted");
        block_on(t.shutdown());
        assert!(!dir.exists());
    }

    #[test]
    fn ranges() {
        assert_eq!(parse_range("bytes=0-", 100), Some((0, 99)));
        assert_eq!(parse_range("bytes=10-19", 100), Some((10, 19)));
        assert_eq!(parse_range("bytes=90-500", 100), Some((90, 99)));
        assert_eq!(parse_range("bytes=-10", 100), Some((90, 99)));
        assert_eq!(parse_range("items=0-1", 100), None);
    }
}
