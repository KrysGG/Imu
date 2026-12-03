// Client for Stremio addons (https://github.com/Stremio/stremio-addon-sdk/blob/master/docs/protocol.md).
// An addon is a manifest URL; everything else is GET <base>/<resource>/<type>/<id>[/<extra>].json.
import { settings } from "./settings.svelte.js";
import DEFAULT_ADDONS from "./default-addons.json";

async function get(u) {
  const r = await fetch(u);
  if (!r.ok) throw new Error(`${r.status} from ${new URL(u).host}`);
  return r.json();
}

/** stremio:// links (the "Install" buttons on addon pages) are https underneath. */
export const normalize = (u) => u.trim().replace(/^stremio:\/\//, "https://");
const base = (addon) => addon.url.replace(/\/manifest\.json([?#].*)?$/, "");
// Ids look like "kitsu:123:4" or "tt0388629:1:2"; addons expect the colons as they are.
const id = (s) => encodeURIComponent(s).replace(/%3A/gi, ":");
const extra = (o) => {
  const s = Object.entries(o)
    .filter(([, v]) => v != null && v !== "")
    .map(([k, v]) => `${k}=${encodeURIComponent(v)}`)
    .join("&");
  return s ? `/${s}` : "";
};

export async function addAddon(u) {
  const url = normalize(u);
  const manifest = await get(url);
  if (!manifest.id || !manifest.resources) throw new Error("That URL is not a Stremio addon manifest.");
  settings.stremioAddons = [...settings.stremioAddons.filter((a) => a.manifest.id !== manifest.id), { url, manifest }];
}

export const removeAddon = (a) =>
  (settings.stremioAddons = settings.stremioAddons.filter((x) => x.url !== a.url));

// Addons Imu comes with (manifests snapshotted in default-addons.json, so they work from the first
// launch). They can be switched off but not removed; a missing one is put back.
/** Stremio's movie/TV database: its lists go in TV Shows, not Anime. */
export const CINEMETA = "com.linvo.cinemeta";
export const isDefault = (a) => DEFAULT_ADDONS.some((d) => d.manifest.id === a.manifest.id);
export const setAddonOn = (a, on) =>
  (settings.stremioAddons = settings.stremioAddons.map((x) => (x.url === a.url ? { ...x, off: !on } : x)));
// Torrentio keeps its settings in the URL: https://torrentio.strem.fun/<k=v|k=v>/manifest.json.
// Without a debrid service it returns torrents (played by Imu's engine); with one, debrid links.
export const TORRENTIO = "com.stremio.torrentio.addon";
export const DEBRIDS = {
  realdebrid: "Real-Debrid", alldebrid: "AllDebrid", premiumize: "Premiumize", debridlink: "DebridLink",
  easydebrid: "EasyDebrid", offcloud: "Offcloud", torbox: "TorBox", putio: "Put.io",
};
const torrentioOpts = (url) => {
  const cfg = url.match(/strem\.fun\/([^/]+)\/manifest\.json/)?.[1] ?? "";
  return new Map(cfg.split(/\||%7C/i).filter(Boolean).map((o) => {
    const [k, ...v] = o.split("=");
    return [k, decodeURIComponent(v.join("="))];
  }));
};
/** { service, key } of a Torrentio addon ("" when it has none). */
export function torrentioDebrid(a) {
  const o = torrentioOpts(a.url);
  const service = Object.keys(DEBRIDS).find((k) => o.has(k)) ?? "";
  return { service, key: o.get(service) ?? "" };
}
/** Sets (or clears, with service "") Torrentio's debrid service, keeping its other options. */
export async function configureTorrentio(a, service, key) {
  const o = torrentioOpts(a.url);
  for (const k of [...Object.keys(DEBRIDS), "debridoptions"]) o.delete(k);
  if (service) {
    o.set(service, key.trim());
    o.set("debridoptions", "nocatalog"); // no "downloads" list in the Anime dropdown
  }
  const cfg = [...o].map(([k, v]) => `${k}=${encodeURIComponent(v)}`).join("|");
  const url = `https://torrentio.strem.fun/${cfg ? `${cfg}/` : ""}manifest.json`;
  const manifest = await get(url);
  if (manifest.id !== TORRENTIO) throw new Error("Torrentio didn't accept that configuration.");
  settings.stremioAddons = settings.stremioAddons.map((x) => (x.url === a.url ? { ...x, url, manifest } : x));
}

/** The addons that are switched on. */
const active = () => settings.stremioAddons.filter((a) => !a.off);

function initAddons() {
  const missing = DEFAULT_ADDONS.filter((d) => !settings.stremioAddons.some((a) => a.manifest.id === d.manifest.id));
  if (missing.length) settings.stremioAddons = [...structuredClone(missing), ...settings.stremioAddons];
  // Pick up addon updates (new catalogs etc.) in the background; the saved copy is used meanwhile.
  for (const a of settings.stremioAddons)
    get(a.url).then(
      (m) => {
        if (m?.id !== a.manifest.id || !m.resources || m.version === a.manifest.version) return;
        settings.stremioAddons = settings.stremioAddons.map((x) => (x.url === a.url ? { ...x, manifest: m } : x));
      },
      () => {},
    );
}
initAddons();

/** Whether an addon serves `resource` ("meta" | "stream") for this type and id. */
export function handles(addon, resource, type, itemId) {
  const m = addon.manifest;
  return (m.resources ?? []).some((r) => {
    if ((typeof r === "string" ? r : r.name) !== resource) return false;
    const types = r.types ?? m.types ?? [];
    const prefixes = r.idPrefixes ?? m.idPrefixes;
    return types.includes(type) && (!prefixes?.length || prefixes.some((p) => itemId.startsWith(p)));
  });
}

/** Every catalog of every addon, flattened. */
export const catalogs = () =>
  active().flatMap((addon) =>
    (addon.manifest.catalogs ?? []).map((c) => {
      const extras = (c.extra ?? []).map((e) => e.name).concat(c.extraSupported ?? []);
      const required = (c.extra ?? []).filter((e) => e.isRequired).map((e) => e.name);
      return {
        key: `${addon.manifest.id}/${c.type}/${c.id}`,
        addon,
        type: c.type,
        id: c.id,
        name: c.name || c.id,
        search: extras.includes("search"),
        skip: extras.includes("skip"),
        // Catalogs that only work with a search term (or a genre) can't be browsed by themselves.
        browsable: required.every((n) => n === "skip"),
      };
    }),
  );

export const catalog = (c, ex = {}) =>
  get(`${base(c.addon)}/catalog/${c.type}/${id(c.id)}${extra(ex)}.json`).then((d) => d.metas ?? []);

/** The first answer from any addon that knows this item. */
export async function meta(type, itemId) {
  const errors = [];
  for (const a of active().filter((a) => handles(a, "meta", type, itemId))) {
    try {
      const d = await get(`${base(a)}/meta/${type}/${id(itemId)}.json`);
      if (d.meta) return d.meta;
    } catch (e) {
      errors.push(e.message);
    }
  }
  throw new Error(errors[0] ?? "None of your addons has details for this title.");
}

/** Streams from every addon that has them, tagged with the addon's name. */
export async function streams(type, videoId) {
  const from = active().filter((a) => handles(a, "stream", type, videoId));
  const all = await Promise.allSettled(
    from.map((a) =>
      get(`${base(a)}/stream/${type}/${id(videoId)}.json`).then((d) =>
        (d.streams ?? []).map((s) => ({ ...s, addon: a.manifest.name })),
      ),
    ),
  );
  return {
    addons: from.length,
    streams: all.flatMap((r) => (r.status === "fulfilled" ? r.value : [])),
    errors: all.flatMap((r, i) => (r.status === "rejected" ? [`${from[i].manifest.name}: ${r.reason.message}`] : [])),
  };
}

/** Subtitles from every addon that has them: [{ id, url, lang, addon }]. */
export async function subtitles(type, videoId) {
  const from = active().filter((a) => handles(a, "subtitles", type, videoId));
  const all = await Promise.allSettled(
    from.map((a) =>
      get(`${base(a)}/subtitles/${type}/${id(videoId)}.json`).then((d) =>
        (d.subtitles ?? []).map((s) => ({ ...s, addon: a.manifest.name })),
      ),
    ),
  );
  return all.flatMap((r) => (r.status === "fulfilled" ? r.value : []));
}

/** Shows and movies played lately, newest first (for Home): [{ id, name, poster, itemType, videoId, season, episode, title, at }]. */
const RECENT = "imu-recent";
export const recent = () => {
  try {
    return JSON.parse(localStorage.getItem(RECENT) ?? "[]");
  } catch {
    return [];
  }
};
export function noteWatched(entry) {
  const list = [{ ...entry, at: Date.now() }, ...recent().filter((r) => r.id !== entry.id)].slice(0, 20);
  localStorage.setItem(RECENT, JSON.stringify(list));
}

export const forgetWatched = (id) => localStorage.setItem(RECENT, JSON.stringify(recent().filter((r) => r.id !== id)));

/** Saved playback position per video id: { t: seconds, d: duration }. */
const KEY = "imu-watch";
export const progress = () => {
  try {
    return JSON.parse(localStorage.getItem(KEY) ?? "{}");
  } catch {
    return {};
  }
};
export function saveProgress(videoId, t, d) {
  if (!(d > 0) || !isFinite(d)) return; // live or not loaded: nothing to resume
  const all = progress();
  all[videoId] = { t: Math.floor(t), d: Math.floor(d), at: Date.now() };
  localStorage.setItem(KEY, JSON.stringify(all));
}
