//! Plays streams whose audio the player can't decode (Dolby Digital, E-AC-3, DTS, TrueHD).
//!
//! GET http://127.0.0.1:4570/<token>/fix?src=<http(s) url>&t=<seconds>&a=<audio track>
//! runs the ffmpeg module on that stream: video copied untouched, audio converted to AAC (same
//! channel layout), sent back as fragmented MP4 that the <video> element plays as it arrives.
//!
//! The same module reads subtitle tracks out of a video (`sub_start` / `sub_text`) for the player.
//!
//! Safety: ffmpeg is the pinned module (checksum checked before first use), started without a
//! shell or window, given only http(s) sources (no local files: protocol whitelist), and writes
//! nothing to disk (output goes straight to the player). One conversion runs at a time; it stops
//! when the player lets go of it, when another starts, and when Imu exits.

use std::io::Read;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{sync_channel, Receiver};
use std::sync::{Arc, Mutex};

const CHUNK: usize = 64 << 10;
/// How far ffmpeg may run ahead of the player: 4096 × 64 KB = 256 MB, a minute or more of 4K.
const AHEAD_CHUNKS: usize = 4096;

#[cfg(not(test))]
pub const PORT: u16 = 4570;
#[cfg(test)]
pub const PORT: u16 = 4580;

pub struct AudioFix {
    token: String,
    port: u16,
    /// Where the module lives; the exe is checked against its pin once, then trusted.
    root: PathBuf,
    checked: Mutex<Option<PathBuf>>,
    current: Mutex<Option<Arc<Mutex<Child>>>>,
    /// Where the running conversion really starts in the video (seconds), read from its first fragment.
    first: Arc<Mutex<Option<f64>>>,
    /// The subtitle track being read out of the video, and the WebVTT text so far.
    sub: Mutex<Option<(Child, Arc<Mutex<String>>)>>,
}

impl AudioFix {
    pub fn new(root: PathBuf) -> Arc<Self> {
        let mut key = [0u8; 16];
        getrandom::fill(&mut key).expect("OS random number generator");
        let listening = crate::listen(PORT);
        let this = Arc::new(Self {
            token: key.iter().map(|b| format!("{b:02x}")).collect(),
            port: listening.as_ref().map_or(PORT, |l| l.1),
            root,
            checked: Mutex::new(None),
            current: Mutex::new(None),
            first: Default::default(),
            sub: Mutex::new(None),
        });
        match listening {
            Some((server, _)) => {
                let t = this.clone();
                std::thread::spawn(move || serve(server, t));
            }
            None => eprintln!("audio fix: no free port"),
        }
        // Check the exe now, so the first video doesn't wait for it to be hashed.
        let t = this.clone();
        std::thread::spawn(move || drop(t.ffmpeg()));
        this
    }

    /// The URL prefix the player adds `?src=…&t=…` to, once the module is installed and intact.
    pub fn base(&self) -> Result<String, String> {
        self.ffmpeg()?;
        Ok(format!("http://127.0.0.1:{}/{}/fix", self.port, self.token))
    }

    fn ffmpeg(&self) -> Result<PathBuf, String> {
        let mut c = self.checked.lock().unwrap();
        if c.is_none() {
            *c = Some(crate::modules::verified_path(&self.root, "ffmpeg", "ffmpeg.exe")?);
        }
        Ok(c.clone().unwrap())
    }

    /// The running conversion's real start (seconds into the video), once its first fragment is out.
    pub fn first(&self) -> Option<f64> {
        *self.first.lock().unwrap()
    }

    pub fn stop(&self) {
        if let Some(c) = self.current.lock().unwrap().take() {
            let _ = c.lock().unwrap().kill();
        }
    }

    /// Starts reading subtitle track `track` (ffmpeg's `0:s:<n>`) out of the video from `t`
    /// seconds on, as WebVTT with the file's own timestamps. ffmpeg reads ahead of playback, so
    /// cues arrive before they're due; a torrent isn't downloaded whole first.
    pub fn sub_start(&self, src: &str, t: f64, track: u32) -> Result<(), String> {
        if !web_source(src) || !t.is_finite() || t < 0.0 || track >= 64 {
            return Err("bad subtitle request".into());
        }
        let mut cmd = Command::new(self.ffmpeg()?);
        cmd.args(["-hide_banner", "-loglevel", "error", "-nostdin"])
            .args(["-protocol_whitelist", "http,https,tcp,tls"])
            .args(["-reconnect", "1", "-reconnect_streamed", "1", "-reconnect_on_network_error", "1", "-reconnect_delay_max", "5"])
            .args(["-ss", &format!("{t:.3}"), "-copyts", "-i", src])
            .args(["-map", &format!("0:s:{track}"), "-c:s", "webvtt", "-f", "webvtt", "-flush_packets", "1", "pipe:1"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        self.sub_stop();
        let mut child = cmd.spawn().map_err(|e| format!("ffmpeg didn't start: {e}"))?;
        let mut out = child.stdout.take().ok_or("no ffmpeg output")?;
        let text = Arc::new(Mutex::new(String::new()));
        let into = text.clone();
        std::thread::spawn(move || {
            let mut buf = [0u8; 16 << 10];
            let mut pending = Vec::new(); // a UTF-8 character can be split between reads
            while let Ok(n @ 1..) = out.read(&mut buf) {
                pending.extend_from_slice(&buf[..n]);
                let ok = match std::str::from_utf8(&pending) {
                    Ok(_) => pending.len(),
                    Err(e) => e.valid_up_to(),
                };
                into.lock().unwrap().push_str(&String::from_utf8_lossy(&pending[..ok]));
                pending.drain(..ok);
            }
            // ffmpeg is done: the last cue has no blank line after it, so end it here.
            let mut t = into.lock().unwrap();
            if !t.is_empty() && !t.ends_with("\n\n") {
                let end = if t.ends_with('\n') { "\n" } else { "\n\n" };
                t.push_str(end);
            }
        });
        *self.sub.lock().unwrap() = Some((child, text));
        Ok(())
    }

    /// The complete cues read since byte `from` (the previous call's end), and where this one ends.
    pub fn sub_text(&self, from: usize) -> (String, usize) {
        let Some((_, text)) = &*self.sub.lock().unwrap() else { return (String::new(), from) };
        let text = text.lock().unwrap();
        let tail = text.get(from..).unwrap_or("");
        // Only whole cues: up to the last blank line (the one after it may still be arriving).
        let end = tail.rfind("\n\n").map_or(0, |i| i + 2);
        (tail[..end].to_string(), from + end)
    }

    pub fn sub_stop(&self) {
        if let Some((mut c, _)) = self.sub.lock().unwrap().take() {
            let _ = c.kill();
        }
    }

    /// Reads just the start of a stream (ffmpeg's header dump) to see whether its audio needs
    /// converting, before the player commits to one way of playing it.
    pub fn probe(&self, src: &str) -> Result<Probe, String> {
        if !web_source(src) {
            return Err("not a web source".into());
        }
        let mut cmd = Command::new(self.ffmpeg()?);
        cmd.args(["-hide_banner", "-nostdin"])
            .args(["-protocol_whitelist", "http,https,tcp,tls"])
            .args(["-i", src])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        let mut child = cmd.spawn().map_err(|e| format!("ffmpeg didn't start: {e}"))?;
        let mut err = child.stderr.take().ok_or("no ffmpeg output")?;
        let reader = std::thread::spawn(move || {
            let mut s = String::new();
            let _ = err.by_ref().take(256 << 10).read_to_string(&mut s);
            s
        });
        // ffmpeg exits by itself once it has read the header; a stuck source is cut off.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while child.try_wait().map_err(|e| e.to_string())?.is_none() {
            if std::time::Instant::now() > deadline {
                let _ = child.kill();
                return Err("the stream took too long to answer".into());
            }
            std::thread::sleep(std::time::Duration::from_millis(30));
        }
        Ok(parse_probe(&reader.join().unwrap_or_default()))
    }

    fn start(&self, src: &str, t: f64, track: u32) -> Result<Output, String> {
        let exe = self.ffmpeg()?;
        let mut cmd = Command::new(exe);
        cmd.args(["-hide_banner", "-loglevel", "error", "-nostdin"])
            .args(["-protocol_whitelist", "http,https,tcp,tls"])
            .args(["-reconnect", "1", "-reconnect_streamed", "1", "-reconnect_on_network_error", "1", "-reconnect_delay_max", "5"])
            // Start video and audio at the same keyframe (at or before t) and keep the file's own
            // timestamps, so they stay in sync and the player can tell exactly where it started.
            .args(["-noaccurate_seek", "-ss", &format!("{t:.3}"), "-copyts", "-i", src])
            .args(["-map", "0:v:0", "-map", &format!("0:a:{track}")])
            .args(["-c:v", "copy", "-c:a", "aac", "-b:a", "384k", "-sn", "-dn"])
            // Fragments every 2 s (and at keyframes), so the player gets data steadily, not one GOP at a time.
            .args(["-f", "mp4", "-movflags", "frag_keyframe+empty_moov+default_base_moof", "-frag_duration", "2000000", "pipe:1"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        self.stop(); // a seek or a new video replaces the running conversion
        let mut child = cmd.spawn().map_err(|e| format!("ffmpeg didn't start: {e}"))?;
        let mut out = child.stdout.take().ok_or("no ffmpeg output")?;
        let child = Arc::new(Mutex::new(child));
        *self.current.lock().unwrap() = Some(child.clone());
        // ffmpeg keeps converting into memory while the player isn't reading (it reads in bursts),
        // so the next part is ready when it's wanted instead of being fetched and converted then.
        let (tx, rx) = sync_channel::<Vec<u8>>(AHEAD_CHUNKS);
        let sent = Arc::new(AtomicU64::new(0));
        let produced = Arc::new(AtomicU64::new(0));
        let (s, p) = (sent.clone(), produced.clone());
        *self.first.lock().unwrap() = None;
        let first = self.first.clone();
        std::thread::spawn(move || {
            let mut head = Vec::new(); // the first bytes, until the start time is found in them
            let started = std::time::Instant::now();
            let mut logged = started;
            loop {
                let mut buf = vec![0u8; CHUNK];
                let n = match out.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => n,
                };
                buf.truncate(n);
                p.fetch_add(n as u64, Ordering::Relaxed);
                if head.len() < (4 << 20) && first.lock().unwrap().is_none() {
                    head.extend_from_slice(&buf);
                    *first.lock().unwrap() = start_time(&head);
                }
                if cfg!(debug_assertions) && logged.elapsed().as_secs() >= 5 {
                    logged = std::time::Instant::now();
                    log(&format!(
                        "{:>5.0}s  ffmpeg made {:>7.1} MB, player took {:>7.1} MB",
                        started.elapsed().as_secs_f64(),
                        p.load(Ordering::Relaxed) as f64 / 1e6,
                        s.load(Ordering::Relaxed) as f64 / 1e6,
                    ));
                }
                if tx.send(buf).is_err() {
                    break; // player gone
                }
            }
        });
        Ok(Output { rx, chunk: Vec::new(), at: 0, sent, child })
    }
}

/// Dev builds only: conversion throughput, to tell slow sources from slow delivery.
fn log(line: &str) {
    use std::io::Write;
    let path = std::env::temp_dir().join("imu-audiofix.log");
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(f, "{line}");
    }
}

/// The converted stream as the response body; dropping it (player gone) stops ffmpeg.
struct Output {
    rx: Receiver<Vec<u8>>,
    chunk: Vec<u8>,
    at: usize,
    sent: Arc<AtomicU64>,
    child: Arc<Mutex<Child>>,
}
impl Read for Output {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.at == self.chunk.len() {
            match self.rx.recv() {
                Ok(c) => (self.chunk, self.at) = (c, 0),
                Err(_) => return Ok(0), // ffmpeg finished
            }
        }
        let n = buf.len().min(self.chunk.len() - self.at);
        buf[..n].copy_from_slice(&self.chunk[self.at..self.at + n]);
        self.at += n;
        self.sent.fetch_add(n as u64, Ordering::Relaxed);
        Ok(n)
    }
}
impl Drop for Output {
    fn drop(&mut self) {
        let _ = self.child.lock().unwrap().kill();
    }
}

#[derive(serde::Serialize, Debug, PartialEq, Default)]
pub struct Track {
    lang: String,
    codec: String,
    title: String,
    /// The player can't decode it (Dolby / DTS / TrueHD): it needs converting.
    fix: bool,
    atmos: bool,
}

#[derive(serde::Serialize, Debug, PartialEq, Default)]
pub struct SubTrack {
    lang: String,
    codec: String,
    title: String,
    /// Text subtitles can be shown; picture ones (PGS, VobSub) can't be turned into text.
    text: bool,
}

#[derive(serde::Serialize, Debug, PartialEq)]
pub struct Probe {
    /// Every audio track, in the file's order (the order the player's audio menu uses too).
    audio: Vec<Track>,
    /// Every subtitle track inside the file, in its order (ffmpeg's `0:s:<n>`).
    subs: Vec<SubTrack>,
    /// The picture is PQ (HDR10 / Dolby Vision base) or HLG.
    hdr: bool,
    duration: Option<f64>,
}

fn parse_probe(dump: &str) -> Probe {
    const UNDECODABLE: &[&str] = &["ac3", "eac3", "dts", "truehd", "mlp"];
    const TEXT_SUBS: &[&str] = &["subrip", "srt", "ass", "ssa", "webvtt", "mov_text", "text"];
    // "  Stream #0:1(jpn): Audio: eac3 (…), …" then its "    Metadata:" lines ("      title : …").
    let mut audio: Vec<Track> = Vec::new();
    let mut subs: Vec<SubTrack> = Vec::new();
    #[derive(PartialEq)]
    enum In {
        Other,
        Audio,
        Sub,
    }
    let mut in_ = In::Other;
    let first = |s: &str| s.split([' ', ',']).next().unwrap_or("").to_string();
    let lang = |head: &str| head.rsplit_once('(').and_then(|(_, x)| x.strip_suffix(')')).unwrap_or("").to_string();
    for l in dump.lines() {
        if let Some((head, a)) = l.split_once(": Audio: ") {
            let codec = first(a);
            audio.push(Track { fix: UNDECODABLE.contains(&codec.as_str()), atmos: a.contains("Atmos"), lang: lang(head), codec, title: String::new() });
            in_ = In::Audio;
        } else if let Some((head, s)) = l.split_once(": Subtitle: ") {
            let codec = first(s);
            subs.push(SubTrack { text: TEXT_SUBS.contains(&codec.as_str()), lang: lang(head), codec, title: String::new() });
            in_ = In::Sub;
        } else if l.trim_start().starts_with("Stream #") {
            in_ = In::Other;
        } else if let Some((_, v)) = l.split_once(':').filter(|(k, _)| k.trim() == "title") {
            match in_ {
                In::Audio => audio.last_mut().unwrap().title = v.trim().to_string(),
                In::Sub => subs.last_mut().unwrap().title = v.trim().to_string(),
                In::Other => {}
            }
        }
    }
    let video = dump.lines().find_map(|l| l.split_once("Video: ").map(|(_, v)| v)).unwrap_or("");
    let duration = dump.lines().find_map(|l| {
        let d = l.trim().strip_prefix("Duration: ")?.split(',').next()?;
        let mut p = d.split(':').map(|x| x.parse::<f64>().ok());
        Some(p.next()?? * 3600.0 + p.next()?? * 60.0 + p.next()??)
    });
    Probe {
        audio,
        subs,
        hdr: video.contains("smpte2084") || video.contains("arib-std-b67"),
        duration,
    }
}

/// The start time of ffmpeg's fragmented MP4: the first track's (video's) timescale from its
/// `mdhd` box, and the first fragment's decode time from its `tfdt` box. Both come before any
/// media data, so only the bytes before the first `mdat` are looked at.
fn start_time(b: &[u8]) -> Option<f64> {
    let end = find(b, b"mdat").unwrap_or(b.len());
    let b = &b[..end];
    let be = |x: &[u8]| x.iter().fold(0u64, |a, &c| (a << 8) | c as u64);
    let m = find(b, b"mdhd")? + 4;
    let scale = if *b.get(m)? == 1 { be(b.get(m + 20..m + 24)?) } else { be(b.get(m + 12..m + 16)?) };
    let t = find(b, b"tfdt")? + 4;
    let base = if *b.get(t)? == 1 { be(b.get(t + 4..t + 12)?) } else { be(b.get(t + 4..t + 8)?) };
    (scale > 0).then(|| base as f64 / scale as f64)
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

fn web_source(s: &str) -> bool {
    (s.starts_with("http://") || s.starts_with("https://")) && !s.chars().any(char::is_control)
}

/// `src`, `t` and `a` from the query string, refusing anything that isn't an http(s) source.
fn parse(query: &str) -> Option<(String, f64, u32)> {
    let mut src = None;
    let mut t = 0.0;
    let mut a = 0;
    for kv in query.split('&') {
        let (k, v) = kv.split_once('=')?;
        let v = crate::sfw::percent_decode(v);
        match k {
            "src" => src = Some(v),
            "t" => t = v.parse::<f64>().ok().filter(|t| t.is_finite() && *t >= 0.0)?,
            "a" => a = v.parse().ok().filter(|a| *a < 64)?,
            _ => {}
        }
    }
    let src = src.filter(|s| web_source(s))?;
    Some((src, t, a))
}

fn serve(server: tiny_http::Server, f: Arc<AudioFix>) {
    let prefix = format!("/{}/fix?", f.token);
    for req in server.incoming_requests() {
        let f = f.clone();
        let prefix = prefix.clone();
        std::thread::spawn(move || {
            let ok = matches!(req.method(), tiny_http::Method::Get);
            let parsed = req.url().strip_prefix(&prefix).filter(|_| ok).and_then(parse);
            let Some((src, t, a)) = parsed else {
                return drop(req.respond(tiny_http::Response::empty(404)));
            };
            match f.start(&src, t, a) {
                Ok(out) => {
                    let headers = ["Content-Type: video/mp4", "Cache-Control: no-store", "Access-Control-Allow-Origin: *"];
                    let body: Box<dyn Read + Send> = Box::new(out);
                    let _ = req.respond(tiny_http::Response::new(
                        200.into(),
                        headers.iter().filter_map(|h| h.parse().ok()).collect(),
                        body,
                        None, // length unknown: sent as it's produced
                        None,
                    ));
                }
                Err(e) => drop(req.respond(tiny_http::Response::from_string(e).with_status_code(500))),
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_ffmpeg_header_dump() {
        let dump = "Input #0, matroska,webm, from 'http://x':\n  Duration: 01:52:33.12, start: 0.000000, bitrate: 15000 kb/s\n  Stream #0:0: Video: hevc (Main 10), yuv420p10le(tv, bt2020nc/bt2020/smpte2084), 3840x1600, 23.98 fps\n  Stream #0:1(eng): Audio: eac3 (Dolby Digital Plus + Dolby Atmos), 48000 Hz, 5.1(side), fltp, 768 kb/s\n  Stream #0:2(eng): Audio: aac (LC), 48000 Hz, stereo";
        let dump = format!("{dump}\n    Metadata:\n      title           : English Atmos\n  Stream #0:3(eng): Subtitle: subrip");
        let p = parse_probe(&dump);
        assert!(p.hdr);
        assert_eq!(p.duration, Some(6753.12));
        assert_eq!(p.audio.len(), 2);
        assert_eq!(p.audio[0], Track { lang: "eng".into(), codec: "eac3".into(), title: String::new(), fix: true, atmos: true });
        assert_eq!(p.audio[1], Track { lang: "eng".into(), codec: "aac".into(), title: "English Atmos".into(), fix: false, atmos: false });
        let sdr = "  Duration: 00:24:00.50, start: 0\n  Stream #0:0: Video: h264 (High), yuv420p(tv, bt709), 1920x1080\n  Stream #0:1(jpn): Audio: aac (LC), 48000 Hz, stereo, fltp\n  Stream #0:2(eng): Audio: ac3, 48000 Hz, 5.1\n    Metadata:\n      title           : English Dub";
        let p = parse_probe(sdr);
        assert!(!p.hdr);
        assert_eq!(p.duration, Some(1440.5));
        assert_eq!((p.audio[0].lang.as_str(), p.audio[0].fix), ("jpn", false));
        assert_eq!((p.audio[1].lang.as_str(), p.audio[1].fix, p.audio[1].title.as_str()), ("eng", true, "English Dub"));
        assert!(parse_probe("  Stream #0:1: Audio: dts (DTS-HD MA), 48000 Hz, 7.1").audio[0].fix);
        assert!(parse_probe("garbage").audio.is_empty());
        let subs = parse_probe(&format!(
            "{dump}\n  Stream #0:4(eng): Subtitle: ass (default)\n    Metadata:\n      title           : Full Subs\n  Stream #0:5(jpn): Subtitle: hdmv_pgs_subtitle\n  Stream #0:6: Attachment: ttf"
        ))
        .subs;
        assert_eq!(subs.len(), 3, "the dump's own subrip track, then these two; the attachment isn't one");
        assert_eq!((subs[0].codec.as_str(), subs[0].text), ("subrip", true));
        assert_eq!(subs[1], SubTrack { lang: "eng".into(), codec: "ass".into(), title: "Full Subs".into(), text: true });
        assert_eq!((subs[2].lang.as_str(), subs[2].text, subs[2].title.as_str()), ("jpn", false, ""));
    }

    /// Live check against a Matroska test file (8 subtitle tracks), with the installed ffmpeg module:
    /// IMU_MODULES=<…\com.imu.reader\modules> cargo test --lib audiofix::tests::live_subs -- --ignored --nocapture
    #[test]
    #[ignore = "needs the internet and the ffmpeg module"]
    fn live_subs() {
        let root = PathBuf::from(std::env::var("IMU_MODULES").expect("IMU_MODULES"));
        let f = AudioFix::new(root);
        let src = "https://raw.githubusercontent.com/ietf-wg-cellar/matroska-test-files/master/test_files/test5.mkv";
        let p = f.probe(src).unwrap();
        assert_eq!(p.subs.len(), 8);
        assert!(p.subs.iter().all(|s| s.text));
        assert_eq!(p.subs[0].lang, "eng");

        // From 20 s on: only the cues after that, with the video's own times.
        f.sub_start(src, 20.0, 0).unwrap();
        let (mut all, mut from) = (String::new(), 0);
        for _ in 0..60 {
            std::thread::sleep(std::time::Duration::from_millis(500));
            let (text, next) = f.sub_text(from);
            assert!(next >= from && text.ends_with("\n\n") || text.is_empty());
            all.push_str(&text);
            from = next;
            if all.contains("Emo") {
                break;
            }
        }
        println!("{all}");
        assert!(all.contains("00:41.626 --> 00:43.548"), "true timestamps");
        assert!(all.contains("I'm telling you,\nEmo..."), "the file's last cue too");
        assert!(!all.contains("colossus"), "nothing from before 20 s");
        f.sub_stop();
        assert_eq!(f.sub_text(0), (String::new(), 0), "stopped");
    }

    #[test]
    fn finds_start_time_in_fragment_headers() {
        // moov … mdhd (v0, timescale 24000) … moof … tfdt (v1, 3_003_000) … mdat
        let mut b = b"....moov....trak....mdia".to_vec();
        b.extend_from_slice(b"\0\0\0\x20mdhd\0\0\0\0");
        b.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0, 0]); // created, modified
        b.extend_from_slice(&24000u32.to_be_bytes());
        b.extend_from_slice(b"....moof....traf\0\0\0\x14tfdt\x01\0\0\0");
        b.extend_from_slice(&3_003_000u64.to_be_bytes());
        b.extend_from_slice(b"....mdat tfdt mdhd junk");
        assert_eq!(start_time(&b), Some(125.125));
        assert_eq!(start_time(b"....moov....mdhd"), None, "incomplete");
    }

    #[test]
    fn only_web_sources_are_accepted() {
        assert_eq!(parse("src=https%3A%2F%2Fx.io%2Fa.mkv&t=12.5&a=1"), Some(("https://x.io/a.mkv".into(), 12.5, 1)));
        assert_eq!(parse("src=http%3A%2F%2F127.0.0.1%3A4569%2Fk%2F3"), Some(("http://127.0.0.1:4569/k/3".into(), 0.0, 0)));
        assert!(parse("src=C%3A%5Csecret.mkv").is_none());
        assert!(parse("src=file%3A%2F%2F%2Fc%3A%2Fx").is_none());
        assert!(parse("src=https%3A%2F%2Fx.io%2Fa%0A-i").is_none(), "no control characters");
        assert!(parse("src=https%3A%2F%2Fx.io&t=-5").is_none());
        assert!(parse("src=https%3A%2F%2Fx.io&t=NaN").is_none());
        assert!(parse("t=3").is_none());
    }
}
