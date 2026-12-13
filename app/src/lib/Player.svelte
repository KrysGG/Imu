<script>
  import Hls from "hls.js";
  import { invoke } from "@tauri-apps/api/core";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { onDestroy, untrack } from "svelte";
  import { back, nav } from "./nav.svelte.js";
  import { android } from "./platform.js";
  import { nativeVideo, attachNative } from "./native-video.js";
  import { settings, hdrSupport } from "./settings.svelte.js";
  import { streams, subtitles, progress, saveProgress, noteWatched } from "./stremio.js";
  import { parseSubs, cueAt, decode, langKey, langName } from "./subs.js";
  import { MODELS, MODULE, SMOOTH, checkGpu, createUpscaler, modelBytes, moduleInstalled, supported as gpuOk } from "./upscale.js";

  let { itemType, show, videos, videoId: start } = $props();

  const native = !!window.__TAURI_INTERNALS__;
  const win = native ? getCurrentWindow() : null;
  const INTRO_WINDOW = 10; // the Skip intro button shows this long…
  const INTRO_SKIP = 80; // …and jumps this far

  // The sidebar is hidden entirely while watching.
  nav.immersive = true;

  let videoId = $state(untrack(() => start));
  let found = $state(null); // { addons, streams, errors }
  let chosen = $state(null);
  let error = $state("");
  let toast = $state(""); // a short note over the video (e.g. why the stream changed)
  let toastTimer;
  const say = (m) => ((toast = m), clearTimeout(toastTimer), (toastTimer = setTimeout(() => (toast = ""), 7000)));
  let menu = $state(null); // "streams" | "subs" | "settings" | null
  let idle = $state(false);
  /** @type {HTMLVideoElement} */
  let video;
  /** @type {HTMLDivElement} */
  let root;
  let hls = null;
  let saved = 0;
  let playing = null; // the video id the <video> currently holds (videoId moves first on "next")
  let idleTimer;

  // Playback state mirrored from the <video> for the controls.
  let t = $state(0);
  let dur = $state(0);
  let buffered = $state(0);
  let paused = $state(true);
  let rate = $state(1);
  let full = $state(false);
  let hover = $state(null); // { x, time } over the seek bar
  let introGone = $state(false);

  // Torrents stream through Imu's sandboxed engine (src-tauri/src/torrent.rs), desktop app only.
  let picks = 0; // bumps on every choose(), so a slow torrent start knows it was replaced
  let torrentId = $state(null);
  let statusTimer;
  let tstatus = $state(null); // { downloaded, size, mbps }
  let connecting = $state(false);
  let waiting = $state(false);

  // Subtitles: addon ones for this episode plus any the stream brings.
  let addonSubs = $state([]);
  let sub = $state(null);
  let subOff = $state(false); // picked "Off" for this episode
  let cues = [];
  let subText = $state("");
  let subDelay = $state(0);
  let subError = $state("");
  let raf;

  // Audio tracks (dub / original): from hls.js for HLS, from video.audioTracks for single files
  // (enabled in the desktop app by the AudioVideoTracks flag in tauri.conf.json).
  let audio = $state([]); // [{ i, label, lang }]
  let audioSel = $state(-1);
  let subPicks = 0; // a slow subtitle download knows it was replaced

  // AI upscaling: a canvas over the video gets each frame 2× upscaled on the GPU (upscale.js).
  /** @type {HTMLCanvasElement} */
  let canvas;
  let up = null; // the GPU upscaler, made on first use
  let have = $state({}); // which upscaling modules are installed
  let upReady = $state(null); // any of them?
  let upShown = $state(false); // the canvas holds the current stream's picture
  let upInfo = $state(null); // { w, h, model, tier, ms }
  let upNote = $state(""); // why it isn't upscaling, or that the GPU can't keep up
  let comparing = $state(false); // held: show the original
  let upBusy = false;
  let upFrame = 0;
  let upLoaded = "";
  let autoTier = "fast"; // Auto quality starts light and steps up while there's time to spare
  let tierCap = 2; // highest tier Auto may go back to after stepping down
  let upFailed = false; // this stream can't be upscaled; don't retry every frame
  let times = [];
  let frameGap = 1 / 24;
  let lastMedia = 0;
  const UP = ["fast", "balanced", "best"];
  const COST = { fast: 1, balanced: 6.9, best: 13.6 }; // relative GPU work per pixel
  // Relative time per tier: measured by the GPU check when it has run (light models use the GPU
  // less efficiently, so the real gap is smaller than the work gap). A step up that turns out too
  // slow is undone after 10 frames and not tried again.
  const cost = (t) => {
    const r = gpu?.ms ? gpu.ms.best / gpu.ms.fast : COST.best;
    return { fast: 1, balanced: r / 2, best: r }[t];
  };
  const QUALITY = { fast: "Fast", balanced: "Balanced", best: "Best" };
  Promise.all([MODULE, SMOOTH].map((id) => moduleInstalled(id).catch(() => false))).then(([janai, smooth]) => {
    have = { [MODULE]: janai, [SMOOTH]: smooth };
    upReady = janai || smooth;
  });
  // How well this GPU copes (a short speed test), only once upscaling is in view.
  let gpu = $state(null);
  $effect(() => {
    if (menu === "enhance" || settings.upscale) untrack(() => checkGpu().then((r) => (gpu = r)));
  });

  $effect(() => {
    if (settings.upscale && upReady) untrack(() => (schedule(), kick()));
    else untrack(() => ((upShown = false), (upNote = "")));
  });
  // A model or quality change shows on the next frame (right away when paused).
  $effect(() => {
    settings.upscaleModel, settings.upscaleQuality;
    untrack(() => {
      autoTier = "fast";
      tierCap = 2;
      times = [];
      upNote = "";
      kick();
    });
  });

  const upOn = () => settings.upscale && upReady && !upFailed;
  const kick = () => upOn() && video?.readyState >= 2 && upscaleNow();
  function schedule() {
    if (!upFrame && video?.requestVideoFrameCallback) upFrame = video.requestVideoFrameCallback(onFrame);
  }
  function onFrame(_, meta) {
    upFrame = 0;
    if (!upOn()) return;
    schedule();
    const gap = meta.mediaTime - lastMedia;
    lastMedia = meta.mediaTime;
    if (gap > 0.005 && gap < 0.2) frameGap += (gap - frameGap) * 0.1;
    upscaleNow();
  }

  // Auto: Smooth (4×) for old low-resolution video, Sharp (2×) above; whichever module is installed.
  function pickModel(h) {
    const janai = have[MODULE];
    let style = settings.upscaleModel;
    if (style === "auto") style = h <= 576 ? (have[SMOOTH] ? "smooth" : "sd") : janai ? "sharp" : "smooth";
    if (style === "smooth" && !have[SMOOTH]) style = "sharp";
    if (style !== "smooth" && !janai) style = "smooth";
    let tier = settings.upscaleQuality === "auto" ? autoTier : settings.upscaleQuality;
    let set = MODELS[style];
    // SD and Smooth come in one size (Best): lighter tiers use Sharp when it's installed.
    if (!set[tier]) janai ? (set = MODELS.sharp) : (tier = "best");
    return { name: set[tier], label: set.label, tier, scale: set === MODELS.smooth ? 4 : 2 };
  }

  async function upscaleNow() {
    const h = video.videoHeight;
    if (upBusy || !chosen || !h) return; // still drawing the last frame: this one is skipped
    if (isHdr(chosen)) {
      upShown = false;
      upNote = "HDR video plays as is: upscaling would turn it into SDR.";
      return;
    }
    if (h > 1100) {
      upShown = false;
      upNote = "This video is already above 1080p, so it plays as is.";
      return;
    }
    upBusy = true;
    const mine = picks;
    try {
      up ??= await createUpscaler(canvas);
      const m = pickModel(h);
      if (m.name !== upLoaded) {
        upShown = false; // show the plain video, not the last model's frame, while switching
        up.load(await modelBytes(m.name));
        upLoaded = m.name;
        times = [];
      }
      const ms = await up.render(video);
      if (mine !== picks) return;
      upShown = true;
      adapt(ms, m);
    } catch (e) {
      upShown = false;
      upFailed = true;
      upNote =
        e?.name === "SecurityError"
          ? "This stream's server doesn't allow upscaling. HLS and torrent streams can be upscaled."
          : `Upscaling stopped: ${e?.message ?? e}`;
      if (String(upNote).includes("GPU was reset")) up = null;
    } finally {
      upBusy = false;
    }
  }

  // Auto quality: start on Fast, step up while frames finish well inside the frame time, step
  // down (and stay down) when they don't.
  function adapt(ms, m) {
    times.push(ms);
    if (!upInfo || upInfo.model !== m.label || upInfo.tier !== m.tier || upInfo.h !== video.videoHeight)
      upInfo = { w: video.videoWidth, h: video.videoHeight, model: m.label, tier: m.tier, scale: m.scale, ms };
    if (times.length < 10) return;
    const med = times.sort((a, b) => a - b)[5];
    times = [];
    upInfo.ms = med;
    const budget = (frameGap * 1000) / (video.playbackRate || 1);
    const slow = med > budget * 0.95;
    upNote = slow ? "Your GPU can't keep up at this quality. Try a lower one, or Auto." : "";
    if (settings.upscaleQuality !== "auto") return;
    let next = UP.indexOf(autoTier);
    if (slow && next > 0) tierCap = --next;
    else if (slow) upNote = "Your GPU can't keep up with this video's resolution.";
    else while (next < tierCap && (med * cost(UP[next + 1])) / cost(autoTier) < budget * 0.85) next++;
    if (UP[next] !== autoTier) upNote = "";
    autoTier = UP[next];
  }

  function toggleUpscale() {
    if (upReady) settings.upscale = !settings.upscale;
    else menu = "enhance";
  }

  let idx = $derived(videos.findIndex((v) => v.id === videoId));
  let ep = $derived(videos[idx]);
  let nextEp = $derived(videos[idx + 1]);
  // Text subtitle tracks inside the video file (MKV releases usually carry them), read out by the
  // ffmpeg module. `embedded` is the track's place among the file's subtitle tracks (ffmpeg 0:s:n).
  let nativeText = $state([]); // Android: subtitle tracks Media3 found in the file
  let embeddedSubs = $derived(
    (nativeVideo ? nativeText : (probed?.subs ?? [])).flatMap((s, i) =>
      s.text ? [{ url: `embedded:${i}`, lang: s.lang, addon: s.title ? `In video · ${s.title}` : "In video", embedded: i }] : [],
    ),
  );
  let allSubs = $derived.by(() => {
    const seen = new Set();
    return [...embeddedSubs, ...(chosen?.subtitles ?? []).map((s) => ({ ...s, addon: chosen.addon })), ...addonSubs].filter(
      (s) => s.url && !seen.has(s.url) && seen.add(s.url),
    );
  });
  let subLangs = $derived(
    [...new Set(allSubs.map((s) => langKey(s.lang)))].sort(
      (a, b) => (b === settings.subLang) - (a === settings.subLang) || langName(a).localeCompare(langName(b)),
    ),
  );
  let showIntro = $derived(settings.skipIntro && !introGone && t < INTRO_WINDOW && dur > INTRO_SKIP + 60 && !waiting);

  // The player (Chromium in WebView2) can't decode Dolby / DTS audio or, usually, HEVC video: such files
  // play silent or not at all. Movie and TV releases often carry them, so streams whose titles say so
  // go last when picking one automatically. Limit: title sniffing only; the probe and the silence check below catch the rest.
  const BAD_AUDIO = /(^|[^a-z])(DDP?|DD\+|E-?AC-?3|AC-?3|DTS(-HD)?|TrueHD|Atmos)([^a-z]|$)/i;
  const BAD_VIDEO = /(^|[^a-z0-9])(x265|HEVC|H\.?265)([^a-z0-9]|$)/i;
  // HDR: HDR10/HDR10+/HLG play as HDR on an HDR screen (the video element does it); Dolby Vision
  // without an HDR10 base (profile 5) shows wrong colours, so it counts as risky.
  const HDR = /(^|[^a-z0-9])(HDR10\+?|HDR|HLG)([^a-z0-9]|$)/i;
  const DV = /(^|[^a-z0-9])(DV|DoVi|Dolby[ .]?Vision)([^a-z0-9]|$)/i;
  const can = hdrSupport();
  const isHdr = (s) => HDR.test(lines(s).join(" "));
  const dvOnly = (s) => !isHdr(s) && DV.test(lines(s).join(" "));
  // Android plays through Media3 and the phone's decoders: Dolby Digital / E-AC3 (Atmos) and HEVC
  // are fine there; DTS and TrueHD usually have no decoder on a phone.
  const NATIVE_BAD_AUDIO = /(^|[^a-z])(DTS(-HD)?|TrueHD)([^a-z]|$)/i;
  const risk = (s) => {
    const t = lines(s).join(" ");
    if (nativeVideo) return (NATIVE_BAD_AUDIO.test(t) ? 2 : 0) + (dvOnly(s) ? 1 : 0);
    return (BAD_AUDIO.test(t) && !fixBase ? 2 : 0) + (BAD_VIDEO.test(t) && !can.hevc ? 1 : 0) + (dvOnly(s) ? 1 : 0);
  };
  // With an HDR screen (and the setting on) HDR streams come first among equally safe ones; without,
  // SDR does, since HDR squeezed onto an SDR screen looks washed out.
  const wantHdr = () => settings.preferHdr && can.screen && can.hevc;
  let tried = []; // streams of this video that turned out silent
  const badAudio = (s) => BAD_AUDIO.test(lines(s).join(" "));

  // HDR / Dolby Atmos badges, top right: shown for a few seconds when a video starts, then with the controls.
  let badges = $state([]);
  let badgeFlash = $state(false);
  let badgeTimer;
  function showBadges() {
    let hdr = null;
    try {
      // The decoded frame says what the picture really is (PQ = HDR10, HLG); titles are the fallback.
      const f = new VideoFrame(video);
      hdr = { pq: "HDR10", hlg: "HLG" }[f.colorSpace?.transfer] ?? null;
      f.close();
    } catch {
      hdr = (probed ? probed.hdr : isHdr(chosen)) ? "HDR" : null;
    }
    // ffmpeg's read of the stream is the truth for Atmos; the stream's name is the fallback.
    const atmos = probed?.audio?.length
      ? probed.audio[fixOff != null || audioSel < 0 ? fixTrack : audioSel]?.atmos
      : /(^|[^a-z])Atmos([^a-z]|$)/i.test(lines(chosen).join(" "));
    badges = [hdr, atmos && "Dolby Atmos"].filter(Boolean);
    if (hdr && !can.screen) say('This is an HDR video. Turn on "Use HDR" in Windows display settings to see it in HDR.');
    badgeFlash = true;
    clearTimeout(badgeTimer);
    badgeTimer = setTimeout(() => (badgeFlash = false), 6000);
  }

  // Audio fix (the ffmpeg module): the same stream with its audio converted to AAC, from a local
  // server. That output can't seek, so the player keeps its own timeline: fixOff is where the
  // converted stream started in the real video, fixDur the real length; seeking restarts it.
  let fixBase = $state(""); // the module's URL ("" = not installed / not the desktop app)
  // The first check hashes the 110 MB exe (slow in dev builds), so the silence check waits for it.
  const fixReady = native ? invoke("audio_fix_base").catch(() => "") : Promise.resolve("");
  fixReady.then((b) => (fixBase = b));
  let srcUrl = ""; // what the <video> was given for this stream (torrent or addon URL)
  let fixOff = $state(null);
  let fixDur = 0;
  let fixTimer = null;
  const now = () => (fixOff ?? 0) + (video?.currentTime ?? 0);
  const total = () => (fixOff != null ? fixDur : video?.duration);
  // Before playing, ffmpeg reads the stream's start (about a second): Dolby / DTS audio goes straight
  // to the conversion, anything else plays as it is. Without the module (or if the check fails) the
  // stream just plays, and the silence check below catches what slips through.
  let probed = $state(null); // { audio: [{ lang, codec, title, fix, atmos }], hdr, duration } for the current stream
  let fixTrack = 0; // which audio track the conversion uses
  let probing = $state(false);
  async function begin(url, mine) {
    srcUrl = url;
    if ((await fixReady) && mine === picks) {
      probing = true;
      probed = await invoke("audio_probe", { src: url }).catch(() => null);
      if (mine !== picks) return;
      probing = false;
      // The track you'd hear: your audio language if the file has it, else the first one.
      const want = probed?.audio?.findIndex((a) => langKey(a.lang) === settings.audioLang) ?? -1;
      fixTrack = Math.max(0, want);
      if (probed?.audio?.[fixTrack]?.fix && probed.duration) {
        const p = progress()[videoId];
        return startFix(p && p.t > 10 && p.t < probed.duration - 30 ? p.t : 0, probed.duration);
      }
    }
    video.src = url;
    video.play().catch(() => {});
  }

  function startFix(at, duration) {
    if (duration) fixDur = duration;
    else if (fixOff == null) fixDur = video.duration;
    fixOff = at;
    fixAt = at;
    fixTimer = "aligning"; // the slider holds still until the real start is known (alignFix)
    checkAt = null;
    video.crossOrigin = "anonymous";
    video.src = `${fixBase}?src=${encodeURIComponent(srcUrl)}&t=${at.toFixed(3)}&a=${fixTrack}`;
    video.play().catch(() => {});
  }
  // ffmpeg starts at the keyframe at or before the asked time, with the file's own timestamps, and
  // reports that start. The element's clock runs from 0 or from that time; either way, line it up.
  let fixAt = 0;
  async function alignFix() {
    const at = fixAt;
    const k = await invoke("audio_fix_start").catch(() => null);
    if (fixOff == null || at !== fixAt) return;
    if (k != null && k <= at + 1 && k >= at - 30) {
      const clock = video.currentTime;
      fixOff = Math.abs(clock - k) < 2 ? 0 : k - clock;
    }
    fixTimer = null;
  }

  function seekTo(x) {
    x = Math.max(0, Math.min(total() || 0, x));
    if (fixOff == null) return void (video.currentTime = x);
    t = x; // move the slider now; restart the conversion once dragging settles
    clearTimeout(fixTimer);
    fixTimer = setTimeout(() => startFix(x), 250);
  }
  const best = (list) =>
    list
      .filter((s) => playable(s) && !tried.includes(s))
      .sort((a, b) => risk(a) - risk(b) || (wantHdr() ? isHdr(b) - isHdr(a) : isHdr(a) - isHdr(b)))[0];
  const playable = (s) => /^https?:\/\//.test(s.url ?? "") || (native && /^[0-9a-f]{40}$/i.test(s.infoHash ?? ""));
  const isHls = (s) => /\.m3u8(\?|$)/i.test(s.url) || /hls|m3u8/i.test(s.behaviorHints?.bingeGroup ?? "");
  const why = (s) =>
    s.infoHash ? "Torrent · desktop app only" : s.ytId ? "YouTube · not supported" : "Opens outside Imu";
  const lines = (s) => [s.name, s.title ?? s.description].filter(Boolean).join("\n").split("\n").filter(Boolean);
  const epLabel = (v) =>
    v ? [v.episode != null && `${v.season ? `S${v.season}` : ""}E${v.episode}`, v.title || v.name].filter(Boolean).join(" · ") : "";
  const mb = (b) => (b >= 1 << 30 ? `${(b / (1 << 30)).toFixed(1)} GB` : `${Math.round(b / (1 << 20))} MB`);
  const clock = (s) => {
    if (!isFinite(s)) return "0:00";
    s = Math.max(0, Math.floor(s));
    const h = Math.floor(s / 3600);
    const m = Math.floor((s % 3600) / 60);
    const ss = String(s % 60).padStart(2, "0");
    return h ? `${h}:${String(m).padStart(2, "0")}:${ss}` : `${m}:${ss}`;
  };

  $effect(() => {
    const v = videoId;
    untrack(() => load(v));
  });

  async function load(v) {
    detach();
    found = chosen = null;
    error = "";
    addonSubs = [];
    setSub(null);
    subOff = subPicked = false;
    subDelay = 0;
    introGone = false;
    subtitles(itemType, v).then((s) => v === videoId && (addonSubs = s));
    const r = await streams(itemType, v);
    if (v !== videoId) return;
    found = r;
    tried = [];
    const first = best(r.streams);
    if (first) choose(first);
    else menu = "streams";
  }

  // Turn on the preferred language when it becomes available, unless "Off" was picked. A track
  // inside the video (listed first) replaces an addon file picked automatically before the video
  // was read: it's made for that release, so it's in sync. One you picked yourself stays.
  let subPicked = false;
  $effect(() => {
    const want = settings.subLang;
    if (!want || subOff) return;
    const s = allSubs.find((x) => langKey(x.lang) === want);
    if (!s || (sub && (subPicked || sub.embedded != null || s.embedded == null))) return;
    untrack(() => setSub(s));
  });

  const showCues = () => {
    subText = cueAt(cues, now() - subDelay);
    raf = requestAnimationFrame(showCues);
  };

  // A subtitle track inside the video: ffmpeg reads it from a little before where playback is, and
  // whole cues are picked up every second. Playback that moves outside what has been read (a seek,
  // the resume jump) restarts the reading there; cues already read are kept.
  let subPoll = null;
  async function readEmbedded(s, mine) {
    if (nativeVideo) {
      // Media3 decodes the track; its current line is drawn like any other subtitle.
      video.selectText(s.embedded);
      subPoll = setInterval(() => mine === subPicks && (subText = video.nativeCue), 100);
      return;
    }
    let from = 0;
    let at = -1; // where the current reading started (seconds)
    let restarted = 0;
    const seen = new Set();
    const restart = async () => {
      at = Math.max(0, now() - 5);
      from = 0;
      restarted = Date.now();
      await invoke("sub_start", { src: srcUrl, t: at, track: s.embedded });
    };
    const poll = async () => {
      if (mine !== subPicks) return;
      const latest = cues.length ? cues[cues.length - 1].start : at;
      const p = now();
      // Back before the start, or well past the last cue read (ffmpeg hasn't got there): read from here.
      if (p < at - 1 || (p > Math.max(latest, at) + 90 && Date.now() - restarted > 20000)) await restart();
      const [text, next] = await invoke("sub_text", { from });
      if (mine !== subPicks) return;
      from = next;
      const fresh = parseSubs(text).filter((c) => !seen.has(`${c.start}|${c.text}`) && seen.add(`${c.start}|${c.text}`));
      if (fresh.length) cues = [...cues, ...fresh].sort((x, y) => x.start - y.start);
    };
    try {
      await restart();
      showCues();
      subPoll = setInterval(() => poll().catch(() => {}), 1000);
    } catch (e) {
      if (mine === subPicks) subError = `Couldn't read that subtitle (${e}). Try another.`;
    }
  }
  function stopEmbedded() {
    clearInterval(subPoll);
    if (subPoll != null) nativeVideo ? video?.selectText?.(-1) : invoke("sub_stop").catch(() => {});
    subPoll = null;
  }

  async function setSub(s) {
    const mine = ++subPicks;
    sub = s;
    cues = [];
    subText = "";
    subError = "";
    cancelAnimationFrame(raf);
    stopEmbedded();
    if (!s) return;
    if (s.embedded != null) return readEmbedded(s, mine);
    try {
      const r = await fetch(s.url);
      if (!r.ok) throw new Error(`${r.status}`);
      const parsed = parseSubs(decode(new Uint8Array(await r.arrayBuffer())));
      if (mine !== subPicks) return;
      if (!parsed.length) throw new Error("no cues");
      cues = parsed;
      showCues();
    } catch (e) {
      if (mine === subPicks) subError = `Couldn't load that subtitle (${e.message}). Try another.`;
    }
  }

  function pickSub(s) {
    subOff = !s;
    subPicked = true;
    if (s) settings.subLang = langKey(s.lang);
    setSub(s);
  }

  // Android: Media3 drives this element (native-video.js).
  const mediaThree = (el) => (nativeVideo ? { destroy: attachNative(el) } : undefined);

  function detach() {
    checkAt = null;
    // A track inside the old stream means nothing for the next one; the preferred language is
    // picked again from whatever the next stream and the addons have.
    if (sub?.embedded != null) setSub(null);
    stopEmbedded();
    if (playing && now() > 5) saveProgress(playing, now(), total());
    if (fixOff != null) invoke("audio_fix_stop").catch(() => {});
    clearTimeout(fixTimer);
    fixTimer = fixOff = probed = null;
    probing = false;
    srcUrl = "";
    badges = [];
    playing = null;
    // Leaving a torrent deletes it and everything it downloaded.
    if (torrentId) invoke("torrent_stop", { id: torrentId }).catch(() => {});
    torrentId = null;
    clearInterval(statusTimer);
    tstatus = null;
    connecting = waiting = false;
    audio = [];
    audioSel = -1;
    upShown = upFailed = false;
    upInfo = null;
    upNote = "";
    autoTier = "fast";
    tierCap = 2;
    times = [];
    frameGap = 1 / 24;
    hls?.destroy();
    hls = null;
    if (video) {
      video.removeAttribute("crossorigin");
      video.removeAttribute("src");
      video.load();
    }
  }

  function choose(s) {
    detach();
    const mine = ++picks;
    chosen = s;
    playing = videoId;
    noteWatched({ ...show, itemType, videoId, season: ep?.season, episode: ep?.episode, title: ep?.title ?? ep?.name });
    error = "";
    saved = 0;
    if (menu === "streams") menu = null;
    if (s.infoHash && !s.url) return startTorrent(s, mine);
    if (isHls(s) && Hls.isSupported() && !nativeVideo) {
      hls = new Hls();
      hls.on(Hls.Events.ERROR, (_, d) => d.fatal && fail());
      hls.on(Hls.Events.AUDIO_TRACKS_UPDATED, readAudio);
      hls.on(Hls.Events.AUDIO_TRACK_SWITCHED, readAudio);
      hls.loadSource(s.url);
      hls.attachMedia(video);
    } else return void begin(s.url, mine);
    video.play().catch(() => {});
  }

  async function startTorrent(s, mine) {
    connecting = true;
    try {
      const trackers = (s.sources ?? []).filter((x) => x.startsWith("tracker:")).map((x) => x.slice(8));
      const r = await invoke("torrent_start", { infoHash: s.infoHash, fileIdx: s.fileIdx ?? null, trackers });
      if (mine !== picks) return invoke("torrent_stop", { id: r.id });
      torrentId = r.id;
      statusTimer = setInterval(async () => (tstatus = await invoke("torrent_status", { id: r.id })), 1000);
      video.crossOrigin = "anonymous"; // so frames can be read for upscaling (the server allows it)
      await begin(r.url, mine);
    } catch (e) {
      if (mine === picks && !String(e).includes("superseded")) {
        error = `Torrent: ${e}`;
        menu = "streams";
      }
    } finally {
      if (mine === picks) connecting = false;
    }
  }

  // A few seconds in, a stream that decoded no audio has a codec the player can't play: try the next
  // one that looks safer (up to 3 times), else say so.
  let checkAt = null;
  async function silent() {
    const mine = picks;
    const base = await fixReady;
    if (mine !== picks) return;
    if (base && srcUrl && !hls) {
      say("Converting this stream's audio so it plays in Imu.");
      return startFix(now());
    }
    tried.push(chosen);
    const next = tried.length <= 3 && best(found.streams);
    if (next && risk(next) < 2) {
      say("That stream's audio (usually Dolby or DTS) can't play in Imu, so it switched to another stream.");
      choose(next);
    } else {
      error = "No sound: this stream's audio (usually Dolby Digital or DTS) can't play in Imu. Pick another stream, ideally one with AAC audio.";
      menu = "streams";
    }
  }

  function fail() {
    if (!chosen) return;
    error = fixOff != null
      ? "Imu couldn't convert this stream's audio. Pick another stream."
      : torrentId
      ? "This video's format can't be decoded here (often HEVC / x265). Pick another stream."
      : "This stream won't play here. Pick another one.";
    menu = "streams";
  }

  // The track's own name, plus its language when that adds something ("Track 2 · Japanese").
  const label = (name, lang, i) => {
    const l = lang ? langName(lang) : "";
    const known = l && l.toLowerCase() !== String(lang).toLowerCase();
    return [name, known && !name?.toLowerCase().includes(l.toLowerCase()) && l].filter(Boolean).join(" · ") || l || `Track ${i + 1}`;
  };

  // File track i in the player's own list: the same, unless it left out the undecodable ones.
  const nativeIdx = (i) =>
    !probed?.audio?.length || video.audioTracks?.length === probed.audio.length ? i : probed.audio.slice(0, i).filter((a) => !a.fix).length;

  function readAudio() {
    if (fixOff != null) {
      // A converted stream carries one track; the menu still offers all of the file's tracks.
      audio = (probed?.audio ?? []).map((a, i) => ({ i, label: label(a.title, a.lang, i), lang: langKey(a.lang) }));
      audioSel = fixTrack;
      return;
    }
    if (hls) {
      audio = hls.audioTracks.map((a, i) => ({ i, label: label(a.name, a.lang, i), lang: langKey(a.lang) }));
      audioSel = hls.audioTrack;
    } else if (video.audioTracks && probed?.audio?.length) {
      // ffmpeg's list is the file's real one (the player may leave out tracks it can't decode).
      audio = probed.audio.map((a, i) => ({ i, label: label(a.title, a.lang, i), lang: langKey(a.lang) }));
      const on = [...video.audioTracks].findIndex((a) => a.enabled);
      audioSel = audio.findIndex((a) => nativeIdx(a.i) === on);
    } else if (video.audioTracks) {
      const list = [...video.audioTracks];
      audio = list.map((a, i) => ({ i, label: label(a.label, a.language, i), lang: langKey(a.language) }));
      audioSel = list.findIndex((a) => a.enabled);
    }
    // Switch to the preferred language once, when a stream first offers it.
    const want = audio.find((a) => a.lang === settings.audioLang);
    if (want && audioSel !== want.i && !audioPicked) setAudio(want.i, false);
  }
  let audioPicked = false;

  function setAudio(i, byUser = true) {
    audioPicked = true;
    if (byUser) settings.audioLang = audio[i]?.lang ?? "";
    // Converted stream, or a track the player can't decode: (re)start the conversion on that track.
    if (fixOff != null || (probed?.audio?.[i]?.fix && fixBase && srcUrl && !hls)) {
      fixTrack = audioSel = i;
      return startFix(now(), fixOff != null ? undefined : video.duration);
    }
    if (hls) hls.audioTrack = i;
    else if (video.audioTracks) [...video.audioTracks].forEach((a, j) => (a.enabled = j === nativeIdx(i)));
    audioSel = i;
  }

  // Resume where it was left, unless that was the very start or the credits.
  function resume() {
    video.volume = settings.volume;
    video.muted = settings.muted;
    video.playbackRate = rate;
    if (fixOff != null) {
      dur = fixDur;
      readAudio();
      if (upOn()) schedule();
      return;
    }
    audioPicked = false;
    readAudio();
    dur = video.duration;
    const p = progress()[videoId];
    const at = p && p.t > 10 && p.t < video.duration - 30 ? p.t : 0;
    // Titles that say Dolby / DTS won't have sound as they are: convert right away.
    if (fixBase && srcUrl && !hls && !probed && badAudio(chosen)) return startFix(at);
    if (at) video.currentTime = at;
    checkAt = video.currentTime + 4;
    if (upOn()) schedule();
  }

  function tick() {
    if (fixTimer) return; // a seek in a converted stream is settling: leave the slider where it was put
    t = now();
    if (checkAt != null && t > checkAt) {
      checkAt = null;
      if (video.webkitAudioDecodedByteCount === 0) silent(); // Chromium-only counter; elsewhere undefined
    }
    if (Math.abs(t - saved) >= 5 && total()) {
      saved = t;
      if (playing) saveProgress(playing, t, total());
    }
  }

  function progressed() {
    const b = video.buffered;
    for (let i = 0; i < b.length; i++) if (b.start(i) <= video.currentTime + 0.5) buffered = (fixOff ?? 0) + b.end(i);
  }

  function ended() {
    if (playing) saveProgress(playing, total(), total());
    if (nextEp) videoId = nextEp.id;
    else detach(); // finished: a torrent's files are deleted right away
  }

  const toggle = () => (video.paused ? video.play().catch(() => {}) : video.pause());
  const seekBy = (s) => seekTo(now() + s);
  function skipIntro() {
    introGone = true;
    seekBy(INTRO_SKIP);
  }
  function setVolume(v) {
    settings.volume = video.volume = Math.max(0, Math.min(1, v));
    settings.muted = video.muted = settings.volume === 0;
  }
  function toggleMute() {
    settings.muted = video.muted = !video.muted;
    if (!video.muted && video.volume === 0) setVolume(0.5);
  }
  function setRate(r) {
    rate = video.playbackRate = r;
  }

  // Element fullscreen covers the app's sidebar; window fullscreen covers the screen.
  async function toggleFull() {
    if (document.fullscreenElement) await document.exitFullscreen();
    else await root.requestFullscreen().catch(() => {});
  }
  function onFullChange() {
    full = !!document.fullscreenElement;
    win?.setFullscreen(full);
  }

  function seekHover(e) {
    const r = e.currentTarget.getBoundingClientRect();
    const x = Math.max(0, Math.min(r.width, e.clientX - r.left));
    hover = { x, time: (x / r.width) * dur };
  }

  function wake() {
    idle = false;
    clearTimeout(idleTimer);
    idleTimer = setTimeout(() => (idle = !menu && !video?.paused), 2500);
  }

  function onKey(e) {
    if (["INPUT", "SELECT", "TEXTAREA"].includes(e.target.tagName) && e.target.type !== "range") return;
    const k = e.key.toLowerCase();
    if (k === " " || k === "k") toggle();
    else if (k === "f") toggleFull();
    else if (k === "m") toggleMute();
    else if (k === "s" && showIntro) skipIntro();
    else if (k === "arrowright") seekBy(10);
    else if (k === "arrowleft") seekBy(-10);
    else if (k === "arrowup") setVolume(video.volume + 0.1);
    else if (k === "arrowdown") setVolume(video.volume - 0.1);
    else if (k === "n" && nextEp) videoId = nextEp.id;
    else if (k === "u") toggleUpscale();
    else if (k === "c") comparing = settings.upscale;
    else return;
    e.preventDefault();
    wake();
  }

  onDestroy(() => {
    nav.immersive = false;
    detach();
    clearTimeout(idleTimer);
    cancelAnimationFrame(raf);
    if (upFrame) video?.cancelVideoFrameCallback(upFrame);
    up?.destroy();
    up = null;
    if (document.fullscreenElement) document.exitFullscreen().catch(() => {});
    win?.setFullscreen(false);
  });
</script>

<svelte:window onkeydown={onKey} onkeyup={(e) => e.key.toLowerCase() === "c" && (comparing = false)} onblur={() => (comparing = false)} />
<svelte:document onfullscreenchange={onFullChange} />

{#snippet icon(d, fill = false)}
  <svg width="22" height="22" viewBox="0 0 24 24" aria-hidden="true" class:fill><path {d} /></svg>
{/snippet}

<div
  class="player"
  class:idle
  class:paused
  bind:this={root}
  onmousemove={wake}
  onmouseleave={() => (idle = !menu && !paused)}
  role="presentation"
>
  <!-- Subtitles are drawn below from addon files, not through <track>. -->
  <!-- svelte-ignore a11y_media_has_caption -->
  <video
    bind:this={video}
    autoplay
    onclick={() => (menu ? (menu = null) : toggle())}
    ondblclick={toggleFull}
    onloadedmetadata={resume}
    onloadeddata={() => {
      if (fixTimer === "aligning") alignFix();
      if (!badges.length) showBadges();
    }}
    ondurationchange={() => fixOff == null && (dur = video.duration)}
    ontimeupdate={tick}
    onprogress={progressed}
    onplay={() => (paused = false)}
    onpause={() => ((paused = true), wake())}
    onended={ended}
    onwaiting={() => (waiting = true)}
    onplaying={() => (waiting = false)}
    onerror={() => !hls && fail()}
    onnativetracks={() => ((nativeText = video.nativeText), readAudio())}
    use:mediaThree
  ></video>
  <canvas bind:this={canvas} class="up" class:show={settings.upscale && upShown && !comparing}></canvas>

  {#if settings.upscale && (comparing || upNote || (settings.upscaleStats && upInfo))}
    <div class="upstat glass">
      {#if comparing}<b>Original</b>{:else if settings.upscaleStats && upInfo && upShown}
        <b>Upscaled</b> {upInfo.w}×{upInfo.h} → {upInfo.w * upInfo.scale}×{upInfo.h * upInfo.scale} · {upInfo.model} {QUALITY[upInfo.tier]} ·
        {upInfo.ms.toFixed(1)} ms
      {/if}
      {#if upNote && !comparing}<span class="warn">{upNote}</span>{/if}
    </div>
  {/if}

  {#if toast}<div class="toast glass">{toast}</div>{/if}

  {#if subText}
    <div class="subtitle {settings.subSize}"><span>{subText}</span></div>
  {/if}

  {#if connecting || probing || ((torrentId || chosen) && waiting)}
    <div class="center">
      <div class="spinner"></div>
      <div class="note">
        {#if connecting}Connecting to peers…
        {:else if probing}Checking the audio…
        {:else if tstatus}Buffering · {mb(tstatus.downloaded)} of {mb(tstatus.size)} · {tstatus.mbps.toFixed(1)} MiB/s
        {:else}Buffering…{/if}
      </div>
    </div>
  {:else if !found}
    <div class="center"><div class="spinner"></div><div class="note">Finding streams…</div></div>
  {:else if !chosen}
    <div class="center note">
      {#if !found.addons}None of your addons provides streams for this. Add a stream addon in Anime → Addons.
      {:else if !found.streams.length}No streams found for this episode.
      {:else}None of these streams can play here.{/if}
    </div>
  {/if}

  {#if badges.length}
    <div class="badges" class:show={badgeFlash || !idle}>
      {#each badges as b (b)}<span class="glass">{b}</span>{/each}
    </div>
  {/if}

  <div class="top">
    <button class="icon" onclick={back} aria-label="Back">{@render icon("M15 5l-7 7 7 7")}</button>
    <div class="title">
      <b>{show.name}</b>
      {#if ep && ep.id !== show.id}<span>{epLabel(ep)}</span>{/if}
    </div>
  </div>

  {#if showIntro}
    <button class="skip glass" onclick={skipIntro}>
      Skip intro {@render icon("M5 5l8 7-8 7zM13 5l8 7-8 7z", true)}
    </button>
  {/if}

  <div class="bottom">
    <div
      class="seek"
      style="--played: {dur ? (t / dur) * 100 : 0}%; --buffered: {dur ? (buffered / dur) * 100 : 0}%"
      onmousemove={seekHover}
      onmouseleave={() => (hover = null)}
      role="presentation"
    >
      <input
        type="range"
        min="0"
        max={dur || 0}
        step="0.1"
        value={t}
        oninput={(e) => seekTo((t = +e.currentTarget.value))}
        aria-label="Seek"
      />
      {#if hover && dur}<div class="tip" style="left: {hover.x}px">{clock(hover.time)}</div>{/if}
    </div>

    <div class="bar">
      <button class="icon" onclick={toggle} aria-label={paused ? "Play" : "Pause"} title="{paused ? 'Play' : 'Pause'} (Space)">
        {@render icon(paused ? "M7 4.5v15l12-7.5z" : "M6.5 4.5h3.5v15H6.5zM14 4.5h3.5v15H14z", true)}
      </button>
      <button class="icon" onclick={() => seekBy(-10)} aria-label="Back 10 seconds" title="Back 10s (←)">
        {@render icon("M11 17l-5-5 5-5M18 17l-5-5 5-5")}
      </button>
      <button class="icon" onclick={() => seekBy(10)} aria-label="Forward 10 seconds" title="Forward 10s (→)">
        {@render icon("M13 7l5 5-5 5M6 7l5 5-5 5")}
      </button>
      {#if nextEp}
        <button class="icon" onclick={() => (videoId = nextEp.id)} aria-label="Next episode" title="Next episode (N): {epLabel(nextEp)}">
          {@render icon("M6 5l9 7-9 7zM18 5v14", true)}
        </button>
      {/if}
      <div class="vol">
        <button class="icon" onclick={toggleMute} aria-label={settings.muted ? "Unmute" : "Mute"} title="Mute (M)">
          {@render icon(
            settings.muted || settings.volume === 0
              ? "M4 9h4l5-4v14l-5-4H4zM16.5 9.5l5 5M21.5 9.5l-5 5"
              : "M4 9h4l5-4v14l-5-4H4zM16 9a4 4 0 0 1 0 6M18.5 6.5a7.5 7.5 0 0 1 0 11",
          )}
        </button>
        <input
          type="range"
          min="0"
          max="1"
          step="0.02"
          value={settings.muted ? 0 : settings.volume}
          style="--v: {(settings.muted ? 0 : settings.volume) * 100}%"
          oninput={(e) => setVolume(+e.currentTarget.value)}
          aria-label="Volume"
        />
      </div>
      <span class="time">{clock(t)} <i>/</i> {clock(dur)}</span>
      <span class="grow"></span>

      <!-- AI upscaling is desktop-only (docs/ANDROID.md). -->
      {#if !android}
      <div class="menu-wrap">
        <button class="icon" class:on={menu === "enhance"} class:lit={settings.upscale && upReady} onclick={() => (menu = menu === "enhance" ? null : "enhance")} aria-label="Enhance" title="AI upscaling (U)">
          {@render icon("M12 3.5l1.9 5.1 5.1 1.9-5.1 1.9L12 17.5l-1.9-5.1L5 10.5l5.1-1.9zM18.5 15.5l.8 2.2 2.2.8-2.2.8-.8 2.2-.8-2.2-2.2-.8 2.2-.8z")}
        </button>
        {#if menu === "enhance"}
          <div class="pop glass enhance">
            <label class="toggle">
              <span>AI upscaling <small>On your GPU while it plays (U)</small></span>
              <input type="checkbox" class="switch" checked={settings.upscale && !!upReady} disabled={!upReady} onchange={(e) => (settings.upscale = e.currentTarget.checked)} />
            </label>
            {#if gpu && gpu.level !== "good"}
              <div class="gpu-warn {gpu.level}"><b>{gpu.gpu}</b> {gpu.note}</div>
            {/if}
            {#if upReady === false}
              <div class="empty-note">
                {gpuOk() ? "Install the upscaling module in Settings → Modules to use this." : "Needs WebGPU, which isn't available here."}
              </div>
            {:else}
              <div class="pop-head">Model</div>
              <div class="chips">
                {#each [["auto", "Auto", "Smooth for 576p and below, Sharp above"], ["smooth", "Smooth", "Real-ESRGAN 4×: smooths old, blocky video"], ["sharp", "Sharp", "AnimeJaNai HD V3 Sharp: crisper lines"], ["hd", "HD", "AnimeJaNai HD V3: gentle cleanup"], ["sd", "SD", "AnimeJaNai SD: for DVD-era sources"]] as [v, l, tip]}
                  <button class:sel={settings.upscaleModel === v} title={tip} onclick={() => (settings.upscaleModel = v)}>{l}</button>
                {/each}
              </div>
              <div class="pop-head">Quality</div>
              <div class="chips">
                {#each [["auto", "Auto", "The best quality your GPU keeps up with"], ["fast", "Fast", ""], ["balanced", "Med", "Balanced"], ["best", "Best", ""]] as [v, l, tip]}
                  <button class:sel={settings.upscaleQuality === v} title={tip} onclick={() => (settings.upscaleQuality = v)}>{l}</button>
                {/each}
              </div>
              {#if ["sd", "smooth"].includes(settings.upscaleModel) && (settings.upscaleQuality === "fast" || settings.upscaleQuality === "balanced")}
                <div class="empty-note">{settings.upscaleModel === "sd" ? "SD" : "Smooth"} comes in Best only, so Sharp is used at this quality.</div>
              {/if}
              {#if (settings.upscaleModel === "smooth" && have[SMOOTH] === false) || (["sharp", "hd", "sd"].includes(settings.upscaleModel) && have[MODULE] === false)}
                <div class="empty-note">That model's module isn't installed (Settings → Modules), so the other one is used.</div>
              {/if}
              <label class="toggle">
                <span>Show stats</span>
                <input type="checkbox" class="switch" bind:checked={settings.upscaleStats} />
              </label>
              <button
                class="opt"
                disabled={!settings.upscale}
                onpointerdown={() => (comparing = true)}
                onpointerup={() => (comparing = false)}
                onpointerleave={() => (comparing = false)}
              >Hold to compare with the original <span>C</span></button>
              {#if upNote}<div class="err">{upNote}</div>{/if}
            {/if}
          </div>
        {/if}
      </div>
      {/if}

      {#if audio.length > 1}
        <div class="menu-wrap">
          <button class="icon" class:on={menu === "audio"} onclick={() => (menu = menu === "audio" ? null : "audio")} aria-label="Audio" title="Audio (dub / original)">
            {@render icon("M4 14v-2a8 8 0 0 1 16 0v2M4 14h3.5v6H4zM16.5 14H20v6h-3.5z")}
          </button>
          {#if menu === "audio"}
            <div class="pop glass subs">
              <div class="pop-head">Audio</div>
              {#each audio as a (a.i)}
                {@const info = probed?.audio?.[a.i]}
                <button class="opt" class:sel={audioSel === a.i} onclick={() => setAudio(a.i)}>
                  {a.label}
                  {#if info}<span class="codec">{info.atmos ? "Atmos" : info.codec.toUpperCase()}{info.fix ? " · converted" : ""}</span>{/if}
                </button>
              {/each}
            </div>
          {/if}
        </div>
      {/if}

      <div class="menu-wrap">
        <button class="icon" class:on={menu === "subs"} class:lit={!!sub} onclick={() => (menu = menu === "subs" ? null : "subs")} aria-label="Subtitles" title="Subtitles">
          {@render icon("M3.5 5.5h17v13h-17zM10.5 10.2a2.2 2.2 0 1 0 0 3.6M17 10.2a2.2 2.2 0 1 0 0 3.6")}
        </button>
        {#if menu === "subs"}
          <div class="pop glass subs">
            <div class="pop-head">Subtitles</div>
            <button class="opt" class:sel={!sub} onclick={() => pickSub(null)}>Off</button>
            {#each subLangs as l}
              {@const list = allSubs.filter((s) => langKey(s.lang) === l)}
              <div class="group">{langName(l)}</div>
              {#each list as s, i (s.url)}
                <button class="opt" class:sel={sub?.url === s.url} onclick={() => pickSub(s)}>
                  {langName(l)}{list.length > 1 ? ` ${i + 1}` : ""} <span>{s.addon}</span>
                </button>
              {/each}
            {:else}
              <div class="empty-note">
                No subtitles for this episode, from your addons or inside the video. Subtitle addons (e.g. OpenSubtitles) add them.
              </div>
            {/each}
            {#if !fixBase && native && !android}
              <div class="empty-note">Install the "Audio fix (ffmpeg)" module in Settings → Modules to use subtitles inside videos too.</div>
            {:else if probed?.subs?.some((s) => !s.text)}
              <div class="empty-note">This video also has picture subtitles (PGS / VobSub), which Imu can't show.</div>
            {/if}
            {#if subError}<div class="err">{subError}</div>{/if}
            {#if sub}
              <div class="pop-head">Timing</div>
              <div class="stepper">
                <button onclick={() => (subDelay = +(subDelay - 0.5).toFixed(1))} aria-label="Subtitles earlier">−</button>
                <span>{subDelay > 0 ? "+" : ""}{subDelay.toFixed(1)}s</span>
                <button onclick={() => (subDelay = +(subDelay + 0.5).toFixed(1))} aria-label="Subtitles later">+</button>
              </div>
            {/if}
          </div>
        {/if}
      </div>

      <div class="menu-wrap">
        <button class="icon" class:on={menu === "settings"} onclick={() => (menu = menu === "settings" ? null : "settings")} aria-label="Video settings" title="Settings">
          {@render icon("M4 7h9M17 7h3M4 17h3M11 17h9M15 5v4M9 15v4")}
        </button>
        {#if menu === "settings"}
          <div class="pop glass">
            <div class="pop-head">Speed</div>
            <div class="chips">
              {#each [0.75, 1, 1.25, 1.5, 2] as r}
                <button class:sel={rate === r} onclick={() => setRate(r)}>{r}×</button>
              {/each}
            </div>
            <div class="pop-head">Subtitle size</div>
            <div class="chips">
              {#each [["small", "S"], ["medium", "M"], ["large", "L"]] as [v, l]}
                <button class:sel={settings.subSize === v} onclick={() => (settings.subSize = v)}>{l}</button>
              {/each}
            </div>
            <label class="toggle">
              <span>Skip intro button <small>First {INTRO_WINDOW}s, jumps {INTRO_SKIP}s</small></span>
              <input type="checkbox" class="switch" bind:checked={settings.skipIntro} />
            </label>
          </div>
        {/if}
      </div>

      <div class="menu-wrap">
        <button class="icon" class:on={menu === "streams"} onclick={() => (menu = menu === "streams" ? null : "streams")} aria-label="Streams" title="Streams">
          {@render icon("M12 3.5l8.5 4.5-8.5 4.5L3.5 8zM3.5 12.5l8.5 4.5 8.5-4.5M3.5 16.5l8.5 4.5 8.5-4.5")}
        </button>
        {#if menu === "streams" && found}
          <div class="pop glass streams">
            <div class="pop-head">Streams · {found.streams.length}</div>
            {#if error}<div class="err">{error}</div>{/if}
            {#each found.errors as e}<div class="err small">{e}</div>{/each}
            {#each found.streams as s, i (i)}
              <button class="stream" class:sel={chosen && s.url === chosen.url && s.infoHash === chosen.infoHash} disabled={!playable(s)} onclick={() => choose(s)}>
                <span class="from">{s.addon}{#if isHdr(s)}<span class="hdr">HDR</span>{:else if dvOnly(s)}<span class="hdr">DV</span>{/if}</span>
                {#each lines(s) as l}<span>{l}</span>{/each}
                {#if !playable(s)}<span class="why">{why(s)}</span>
                {:else if risk(s) >= 2}<span class="why">{nativeVideo ? "DTS / TrueHD audio · may have no sound" : "Dolby / DTS audio · may have no sound (install Audio fix in Settings → Modules)"}</span>
                {:else if dvOnly(s)}<span class="why">Dolby Vision only · colours may be wrong</span>
                {:else if risk(s)}<span class="why">HEVC video · may not play</span>{/if}
              </button>
            {/each}
          </div>
        {/if}
      </div>

      <button class="icon" onclick={toggleFull} aria-label="Fullscreen" title="Fullscreen (F)">
        {@render icon(full ? "M9 4v5H4M20 9h-5V4M15 20v-5h5M4 15h5v5" : "M4 9V4h5M15 4h5v5M20 15v5h-5M9 20H4v-5")}
      </button>
    </div>
  </div>
</div>

<style>
  .player {
    position: absolute; inset: 0; background: #000; color: #fff; overflow: hidden;
    --glass: rgba(18, 18, 22, 0.62);
    --line-w: rgba(255, 255, 255, 0.12);
  }
  .player.idle { cursor: none; }
  video { width: 100%; height: 100%; display: block; }
  .up {
    position: absolute; inset: 0; width: 100%; height: 100%; object-fit: contain;
    pointer-events: none; visibility: hidden;
  }
  .up.show { visibility: visible; }
  .upstat {
    position: absolute; top: 16px; right: 18px; max-width: 420px; pointer-events: none;
    padding: 6px 12px; border-radius: 10px; font-size: 12px; font-variant-numeric: tabular-nums;
    display: flex; flex-direction: column; gap: 2px; color: rgba(255, 255, 255, 0.85);
  }
  .upstat .warn { color: #ffcc80; }
  .gpu-warn { margin: 0 6px 6px; padding: 8px 10px; border-radius: 8px; font-size: 12px; line-height: 1.4; background: rgba(255, 138, 128, 0.14); color: #ffb4ab; }
  .gpu-warn.limited { background: rgba(230, 180, 80, 0.14); color: #ffd98a; }
  .gpu-warn b { display: block; color: #fff; font-weight: 600; }
  .opt:disabled { opacity: 0.4; }

  button { color: #fff; }
  .icon {
    display: grid; place-items: center; width: 40px; height: 40px; padding: 0;
    border: 0; border-radius: 10px; background: none; color: rgba(255, 255, 255, 0.88);
    transition: background 0.15s, color 0.15s, transform 0.1s;
  }
  .icon:hover { background: rgba(255, 255, 255, 0.12); color: #fff; }
  .icon:active { transform: scale(0.92); }
  .icon.on { background: rgba(255, 255, 255, 0.16); }
  .icon.lit { color: var(--accent); }
  svg { fill: none; stroke: currentColor; stroke-width: 1.8; stroke-linecap: round; stroke-linejoin: round; }
  svg.fill { fill: currentColor; stroke-width: 1.2; }

  .glass {
    background: var(--glass);
    backdrop-filter: blur(20px) saturate(1.5);
    -webkit-backdrop-filter: blur(20px) saturate(1.5);
    border: 1px solid var(--line-w);
    box-shadow: 0 12px 40px rgba(0, 0, 0, 0.45);
  }

  .badges {
    position: absolute; top: 16px; right: 18px; z-index: 3; display: flex; gap: 6px; pointer-events: none;
    opacity: 0; transition: opacity 0.4s ease;
  }
  .badges.show { opacity: 1; }
  .badges span { padding: 4px 9px; border-radius: 7px; font-size: 12px; font-weight: 700; letter-spacing: 0.04em; }
  /* Chrome fades out together when idle. */
  .top, .bottom { transition: opacity 0.3s ease, transform 0.3s ease; }
  .idle .top, .idle .bottom { opacity: 0; pointer-events: none; }
  .idle .top { transform: translateY(-8px); }
  .idle .bottom { transform: translateY(8px); }

  .top {
    position: absolute; left: 0; right: 0; top: 0;
    display: flex; align-items: center; gap: 8px; padding: 14px 18px 40px;
    background: linear-gradient(rgba(0, 0, 0, 0.7), transparent);
  }
  .title { display: flex; flex-direction: column; min-width: 0; line-height: 1.25; }
  .title b { font-size: 15px; }
  .title span { font-size: 13px; color: rgba(255, 255, 255, 0.65); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }

  .bottom {
    position: absolute; left: 0; right: 0; bottom: 0; z-index: 2; /* menus above the subtitles */
    padding: 40px 18px 12px;
    background: linear-gradient(transparent, rgba(0, 0, 0, 0.78));
  }
  .bar { display: flex; align-items: center; gap: 2px; }
  .grow { flex: 1; }
  .time { font-size: 13px; font-variant-numeric: tabular-nums; color: rgba(255, 255, 255, 0.85); margin-left: 10px; white-space: nowrap; }
  .time i { font-style: normal; color: rgba(255, 255, 255, 0.4); margin: 0 3px; }

  /* Seek bar: played and buffered drawn in the track, a thumb that grows on hover. */
  .seek { position: relative; height: 18px; display: flex; align-items: center; margin: 0 6px 4px; }
  .seek input, .vol input {
    -webkit-appearance: none; appearance: none; width: 100%; margin: 0; cursor: pointer;
    background: none; border: 0; border-radius: 0; padding: 0; outline: none;
  }
  .seek input { height: 18px; }
  .seek input::-webkit-slider-runnable-track {
    height: 4px; border-radius: 4px; transition: height 0.15s;
    background: linear-gradient(to right,
      var(--accent) var(--played), rgba(255, 255, 255, 0.45) var(--played),
      rgba(255, 255, 255, 0.45) var(--buffered), rgba(255, 255, 255, 0.18) var(--buffered));
  }
  .seek:hover input::-webkit-slider-runnable-track { height: 6px; }
  .seek input::-webkit-slider-thumb {
    -webkit-appearance: none; width: 14px; height: 14px; border-radius: 50%; margin-top: -5px;
    background: #fff; box-shadow: 0 0 0 4px color-mix(in srgb, var(--accent) 40%, transparent);
    transform: scale(0); transition: transform 0.15s;
  }
  .seek:hover input::-webkit-slider-thumb { transform: scale(1); margin-top: -4px; }
  .tip {
    position: absolute; bottom: 22px; transform: translateX(-50%); pointer-events: none;
    font-size: 12px; font-variant-numeric: tabular-nums; padding: 3px 8px; border-radius: 6px;
    background: var(--glass); border: 1px solid var(--line-w);
  }

  .vol { display: flex; align-items: center; }
  .vol input { width: 0; opacity: 0; height: 18px; transition: width 0.2s, opacity 0.2s; }
  .vol:hover input, .vol input:focus-visible { width: 84px; opacity: 1; margin-right: 6px; }
  .vol input::-webkit-slider-runnable-track {
    height: 4px; border-radius: 4px;
    background: linear-gradient(to right, #fff var(--v), rgba(255, 255, 255, 0.25) var(--v));
  }
  .vol input::-webkit-slider-thumb {
    -webkit-appearance: none; width: 12px; height: 12px; border-radius: 50%; margin-top: -4px; background: #fff;
  }

  .skip {
    position: absolute; right: 28px; bottom: 104px;
    display: flex; align-items: center; gap: 8px;
    padding: 10px 14px 10px 18px; border-radius: 12px; font-weight: 600; font-size: 14px;
    animation: rise 0.25s ease;
  }
  .skip svg { width: 16px; height: 16px; }
  .skip:hover { background: rgba(255, 255, 255, 0.2); }
  @keyframes rise { from { opacity: 0; transform: translateY(8px); } }

  .subtitle {
    position: absolute; left: 6%; right: 6%; bottom: 9%; pointer-events: none;
    display: flex; justify-content: center; text-align: center;
    transition: bottom 0.3s ease;
  }
  .player:not(.idle) .subtitle { bottom: 110px; }
  .player:has(.skip) .subtitle { bottom: 170px; } /* clear the Skip intro button */
  .subtitle span {
    white-space: pre-line; line-height: 1.3; font-weight: 600;
    padding: 0.15em 0.5em; border-radius: 6px; background: rgba(0, 0, 0, 0.55);
    text-shadow: 0 1px 3px rgba(0, 0, 0, 0.9);
    box-decoration-break: clone; -webkit-box-decoration-break: clone;
  }
  .subtitle.small span { font-size: clamp(14px, 2.2vw, 22px); }
  .subtitle.medium span { font-size: clamp(16px, 2.8vw, 30px); }
  .subtitle.large span { font-size: clamp(20px, 3.6vw, 40px); }

  .center {
    position: absolute; inset: 0; display: grid; place-content: center; place-items: center; gap: 14px;
    text-align: center; pointer-events: none; padding: 40px;
  }
  .note { color: rgba(255, 255, 255, 0.75); font-size: 14px; }

  .menu-wrap { position: relative; }
  .codec { margin-left: 8px; font-size: 11px; color: rgba(255, 255, 255, 0.5); }
  .pop {
    position: absolute; right: 0; bottom: 50px; width: 260px; max-height: min(60vh, 460px);
    overflow-y: auto; padding: 8px; border-radius: 14px;
    display: flex; flex-direction: column; gap: 2px;
    animation: rise 0.18s ease;
  }
  .pop.streams { width: 340px; }
  .pop.enhance { width: 310px; }
  .pop-head { font-size: 11px; font-weight: 700; letter-spacing: 0.06em; text-transform: uppercase; color: rgba(255, 255, 255, 0.5); padding: 8px 10px 4px; }
  .group { font-size: 11px; color: rgba(255, 255, 255, 0.45); padding: 6px 10px 2px; }
  .opt {
    display: flex; justify-content: space-between; gap: 10px; text-align: left;
    padding: 7px 10px; border: 0; border-radius: 8px; background: none; font-size: 13px;
  }
  .opt span { color: rgba(255, 255, 255, 0.45); font-size: 11px; }
  .opt:hover { background: rgba(255, 255, 255, 0.1); }
  .opt.sel { background: color-mix(in srgb, var(--accent) 35%, transparent); }
  .chips { display: flex; gap: 4px; padding: 2px 6px 6px; }
  .chips button {
    flex: 1; padding: 6px 0; font-size: 13px; border-radius: 8px;
    background: rgba(255, 255, 255, 0.08); border: 1px solid transparent;
  }
  .chips button:hover { background: rgba(255, 255, 255, 0.14); }
  .chips button.sel { background: color-mix(in srgb, var(--accent) 40%, transparent); border-color: var(--accent); }
  .toggle { display: flex; align-items: center; justify-content: space-between; gap: 10px; padding: 10px; font-size: 13px; cursor: pointer; }
  .toggle small { display: block; color: rgba(255, 255, 255, 0.5); font-size: 11px; }
  .stepper { display: flex; align-items: center; gap: 8px; padding: 2px 10px 6px; }
  .stepper button { width: 30px; height: 28px; padding: 0; border-radius: 8px; background: rgba(255, 255, 255, 0.1); border: 0; }
  .stepper span { flex: 1; text-align: center; font-size: 13px; font-variant-numeric: tabular-nums; }
  .empty-note { font-size: 12px; color: rgba(255, 255, 255, 0.55); padding: 6px 10px 10px; }

  .stream {
    display: flex; flex-direction: column; align-items: flex-start; gap: 2px;
    text-align: left; white-space: pre-wrap; overflow-wrap: anywhere; font-size: 12px; line-height: 1.35;
    color: rgba(255, 255, 255, 0.85); background: none; border: 1px solid transparent;
    padding: 8px 10px; border-radius: 10px;
  }
  .stream:hover:not(:disabled) { background: rgba(255, 255, 255, 0.1); }
  .stream.sel { border-color: var(--accent); background: rgba(255, 255, 255, 0.08); }
  .stream:disabled { opacity: 0.45; cursor: default; }
  .hdr { margin-left: 6px; padding: 0 5px; border-radius: 4px; background: var(--accent); color: #fff; font-size: 10px; }
  .from { font-weight: 600; font-size: 11px; color: var(--accent); text-transform: uppercase; letter-spacing: 0.04em; }
  .why { color: rgba(255, 255, 255, 0.6); font-style: italic; }
  .toast {
    position: absolute; top: 18px; left: 50%; transform: translateX(-50%); z-index: 5; max-width: min(560px, 90%);
    padding: 9px 16px; border-radius: 10px; font-size: 13px; text-align: center; pointer-events: none;
  }
  .err { color: #ff8a80; font-size: 12px; padding: 6px 10px; }
  .err.small { font-size: 11px; }
</style>
