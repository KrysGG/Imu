// App preferences, kept in this machine's browser storage. Server-side options (updates, downloads,
// backups) live on the Suwayomi server instead and are edited straight through the API.
const KEY = "imu-settings";

const DEFAULTS = {
  // First-launch setup
  setupDone: false,
  focus: "anime", // anime | tv | movies: what Home puts first
  showAnime: true, // off hides the Anime tab and anime lists
  // Appearance
  theme: "dark", // system | dark | light | amoled
  accent: "#8b7cff",
  coverSize: "medium", // small | medium | large
  unreadBadges: true,
  // Library
  libraryTab: "Recent", // Recent | Reading | Backlog
  librarySort: "title", // title | unread | recent (within a shelf)
  updateOnStart: false,
  sidebarCollapsed: false,
  extTab: "available", // available | installed | repos
  watchTab: "discover", // discover | addons
  watchCatalog: "", // last catalog key picked in Anime
  tvCatalog: "", // last catalog key picked in TV Shows
  stremioAddons: [], // [{url, manifest}]
  // Video player
  skipIntro: true, // "Skip intro" button for the first 10 seconds
  subLang: "eng", // preferred subtitle language; "" = off
  audioLang: "", // preferred audio language (e.g. "jpn" for original, "eng" for dub); "" = the file's default
  subSize: "medium",
  preferHdr: true, // pick HDR streams when the screen shows HDR and HEVC can be decoded
  volume: 1,
  muted: false,
  // AI upscaling (the AnimeJaNai module)
  upscale: false,
  upscaleModel: "auto", // auto (SD for ≤576p, else Sharp) | hd | sharp | sd
  upscaleQuality: "auto", // auto (best that keeps up) | fast | balanced | best
  upscaleStats: false,
  disabledRepos: [], // [{indexUrl, name}] switched off in Extensions → Repositories
  // Manga page
  chapterSortDesc: true,
  episodeSortDesc: false, // anime episodes: oldest first by default
  // Reader
  readerMode: "curl", // curl | webtoon
  rtl: true,
  turnSpeed: "normal", // instant | fast | normal | slow
  readerBg: "dark", // black | dark | white
  pageNumber: true,
  stripWidth: 860,
};

function load() {
  try {
    return { ...DEFAULTS, ...JSON.parse(localStorage.getItem(KEY) ?? "{}") };
  } catch {
    return { ...DEFAULTS };
  }
}

export const settings = $state(load());
/** [id, label, about, icon path] for the "what do you mostly watch" choice. */
export const FOCUS = [
  ["anime", "Anime", "Seasonal and classic anime", "M3 6h18v12H3zM10 9.5l4.5 2.5-4.5 2.5z"],
  ["tv", "TV shows", "Series and new episodes", "M3 7h18v12H3zM8 3l4 4 4-4"],
  ["movies", "Movies", "New and popular films", "M4 4h16v16H4zM8 4v16M16 4v16M4 9h4M4 15h4M16 9h4M16 15h4"],
];
/** Sets the focus; TV & Movies then opens on that kind's popular list. */
export function setFocus(f) {
  settings.focus = f;
  if (f !== "anime") settings.tvCatalog = `com.linvo.cinemeta/${f === "movies" ? "movie" : "series"}/top`;
}
/** What this PC can do for HDR video: an HDR screen (Windows "Use HDR" on) and HEVC decoding
 * (most HDR releases are HEVC; Windows needs the HEVC Video Extensions and a GPU that decodes it). */
export function hdrSupport() {
  const hevc = 'video/mp4; codecs="hvc1.2.4.L153.B0"'; // HEVC Main 10
  let decodes = false;
  try {
    decodes = MediaSource.isTypeSupported(hevc) || document.createElement("video").canPlayType(hevc) === "probably";
  } catch {}
  return { screen: matchMedia("(dynamic-range: high)").matches, hevc: decodes };
}
export const resetSettings = () => Object.assign(settings, DEFAULTS);

export const ACCENTS = ["#8b7cff", "#4f8cff", "#2bb3a3", "#4caf6a", "#f2a93b", "#ff7a59", "#ff5c8a", "#c06cff"];
export const COVER_WIDTH = { small: 120, medium: 150, large: 190 };
export const TURN_MS = { instant: 0, fast: 380, normal: 650, slow: 950 };
export const READER_BG = { black: "#000000", dark: "#0e0e11", white: "#ffffff" };

const dark = matchMedia("(prefers-color-scheme: dark)");

$effect.root(() => {
  let systemDark = $state(dark.matches);
  dark.addEventListener("change", (e) => (systemDark = e.matches));

  $effect(() => {
    const json = JSON.stringify(settings);
    try {
      localStorage.setItem(KEY, json);
    } catch {}
  });

  $effect(() => {
    const root = document.documentElement;
    root.dataset.theme = settings.theme === "system" ? (systemDark ? "dark" : "light") : settings.theme;
    root.style.setProperty("--accent", settings.accent);
    root.style.setProperty("--cover-w", COVER_WIDTH[settings.coverSize] + "px");
  });
});
