// Android: the <video> element in Player.svelte is driven by Media3 (video/NativeVideo.kt), which
// plays behind the transparent WebView. The element keeps its usual API and events (src, play,
// currentTime, audioTracks, timeupdate, loadedmetadata...), so the player code barely changes.
// Extra: `nativeText` lists subtitle tracks inside the file, `nativeCue` is the line showing now,
// `selectText(i)` picks one (-1 = off).
import { settings } from "./settings.svelte.js";

const bridge = window.ImuVideo;
export const nativeVideo = !!bridge;

/** Hooks the element to Media3; returns a function that unhooks it. */
export function attachNative(el) {
  let s = {}; // Media3's latest state
  let src = "";
  let gen = -1; // the load whose metadata has been announced
  let wantPlay = true;
  let volume = 1;
  let muted = false;
  let rate = 1;
  let pos = 0; // where playback is, kept between polls (seeks show at once)
  let seekAt = 0;
  const fire = (type) => el.dispatchEvent(new Event(type));
  const def = (name, get, set) => Object.defineProperty(el, name, { configurable: true, get, set });

  def("src", () => src, (v) => {
    src = v || "";
    if (!src) return stop();
    gen = -1;
    pos = 0;
    wantPlay = true;
    document.documentElement.classList.add("native-video");
    bridge.load(src, settings.audioLang || "");
  });
  def("currentTime", () => pos, (v) => {
    pos = Math.max(0, +v || 0);
    seekAt = Date.now();
    bridge.seek(pos);
    fire("seeking");
    fire("timeupdate");
  });
  def("duration", () => (s.dur > 0 ? s.dur : NaN));
  def("paused", () => !wantPlay);
  def("ended", () => s.state === "ended");
  def("readyState", () => (s.state === "ready" || s.state === "ended" ? 4 : s.state === "buffering" ? 2 : 0));
  def("videoWidth", () => s.w || 0);
  def("videoHeight", () => s.h || 0);
  def("buffered", () => ({ length: s.buffered ? 1 : 0, start: () => 0, end: () => s.buffered || 0 }));
  def("volume", () => volume, (v) => ((volume = +v), apply()));
  def("muted", () => muted, (v) => ((muted = !!v), apply()));
  def("playbackRate", () => rate, (v) => ((rate = +v || 1), bridge.rate(rate)));
  def("webkitAudioDecodedByteCount", () => undefined); // no silence check: Media3 reports its own errors
  def("audioTracks", () =>
    (s.audio ?? []).map((a, i) => ({
      label: a.label,
      language: a.lang,
      get enabled() {
        return a.sel;
      },
      set enabled(v) {
        if (v) bridge.audio(i);
      },
    })),
  );
  def("nativeText", () => (s.text ?? []).map((t) => ({ lang: t.lang, title: t.label, text: t.text })));
  def("nativeCue", () => s.cue || "");
  el.selectText = (i) => bridge.text(i);
  el.play = () => ((wantPlay = true), bridge.play(), fire("play"), Promise.resolve());
  el.pause = () => ((wantPlay = false), bridge.pause(), fire("pause"));
  el.load = () => {};
  const removeAttribute = el.removeAttribute.bind(el);
  el.removeAttribute = (n) => (n === "src" ? stop() : removeAttribute(n));

  function apply() {
    bridge.volume(muted ? 0 : volume);
  }
  function stop() {
    src = "";
    s = {};
    gen = -1;
    bridge.stop();
    document.documentElement.classList.remove("native-video");
  }

  let last = {};
  const poll = setInterval(() => {
    if (!src) return;
    const n = JSON.parse(bridge.state());
    if (n.gen == null) return;
    s = n;
    // A seek just asked for: Media3 may still report the old place for a moment.
    if (Date.now() - seekAt > 600) pos = n.pos;
    if (n.error && n.error !== last.error) fire("error");
    if (n.gen !== gen && n.state === "ready" && n.dur > 0) {
      gen = n.gen;
      apply();
      bridge.rate(rate);
      fire("loadedmetadata");
      fire("durationchange");
      fire("loadeddata");
      fire("nativetracks");
    } else if (gen === n.gen && JSON.stringify([n.audio, n.text]) !== JSON.stringify([last.audio, last.text])) fire("nativetracks");
    if (n.state === "buffering" && last.state !== "buffering") fire("waiting");
    if (n.state === "ready" && n.playing && (last.state !== "ready" || !last.playing)) fire("playing");
    if (n.playing !== last.playing && last.playing != null && n.playing !== wantPlay) {
      wantPlay = n.playing; // paused from outside (the app went to the background)
      fire(n.playing ? "play" : "pause");
    }
    if (n.state === "ended" && last.state !== "ended") fire("ended");
    if (n.buffered !== last.buffered) fire("progress");
    if (n.playing && n.state === "ready") fire("timeupdate");
    last = n;
  }, 200);

  return () => {
    clearInterval(poll);
    if (src) stop();
  };
}
