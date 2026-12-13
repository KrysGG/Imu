import { invoke } from "@tauri-apps/api/core";
import { android } from "./platform.js";

// The app picks its ports at launch (src-tauri/src/lib.rs `ports`): Windows may have reserved the
// usual ones. These defaults stay for the UI opened in a plain browser.
export let SERVER = "http://127.0.0.1:4567";
let SFW = "http://127.0.0.1:4568/sfw?url=";
const ports = (window.__TAURI_INTERNALS__ ? invoke("ports") : Promise.resolve(null)).then(
  (p) => {
    if (!p) return;
    if (!android) SERVER = `http://127.0.0.1:${p.manga}`; // Android: MangaServer, below
    SFW = `http://127.0.0.1:${p.sfw}/sfw?url=`;
  },
  () => {},
);

/** Repo URLs through Imu's NSFW filter (src-tauri/src/sfw.rs), whatever port they were saved with. */
const SFW_RE = /^http:\/\/127\.0\.0\.1:\d+\/sfw\?url=/;
export const sfw = {
  is: (u) => SFW_RE.test(u),
  wrap: (u) => SFW + encodeURIComponent(u),
  upstream: (u) => (SFW_RE.test(u) ? decodeURIComponent(u.replace(SFW_RE, "")) : u),
  /** The same filtered repo on this launch's filter port. */
  current: (u) => u.replace(SFW_RE, SFW),
};

/** Server-relative path (thumbnails, pages) to an absolute URL. */
export const url = (path) => (!path ? "" : path.startsWith("http") ? path : SERVER + path);

/**
 * A manga's cover URL. The server's cover path is only /manga/<id>/thumbnail, and ids get reused
 * when the server's database is new, so the title goes in too: the browser cache (a day) then
 * never shows another manga's cover under this one.
 */
export function cover(m) {
  if (!m?.thumbnailUrl || m.thumbnailUrl.startsWith("http")) return url(m?.thumbnailUrl);
  let h = 0;
  for (const c of m.title ?? "") h = (h * 31 + c.charCodeAt(0)) | 0;
  return `${url(m.thumbnailUrl)}?t=${(h >>> 0).toString(36)}`;
}

export async function gql(query, variables = {}) {
  await ports;
  const res = await fetch(SERVER + "/api/graphql", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ query, variables }),
  });
  const json = await res.json();
  if (json.errors?.length) throw new Error(json.errors.map((e) => e.message).join("\n"));
  return json.data;
}

const CARD = "id title thumbnailUrl inLibrary unreadCount";

const gqlApi = {
  ping: () => gql("{ aboutServer { version } }"),

  library: () =>
    gql(`{ mangas(condition: {inLibrary: true}, order: {by: TITLE}) { nodes { ${CARD} inLibraryAt
      lastReadChapter { lastReadAt name chapterNumber } categories { nodes { id } } } } }`).then((d) => d.mangas.nodes),

  categories: () => gql("{ categories { nodes { id name } } }").then((d) => d.categories.nodes),

  createCategory: (name) =>
    gql("mutation($n: String!) { createCategory(input: {name: $n}) { category { id name } } }", { n: name }).then(
      (d) => d.createCategory.category,
    ),

  setCategories: (id, add, remove) =>
    gql(
      `mutation($id: Int!, $add: [Int!], $remove: [Int!]) {
        updateMangaCategories(input: {id: $id, patch: {addToCategories: $add, removeFromCategories: $remove}}) {
          clientMutationId } }`,
      { id, add, remove },
    ),

  updateLibrary: () => gql("mutation { updateLibrary(input: {}) { clientMutationId } }"),

  sources: () =>
    gql("{ sources { nodes { id displayName lang iconUrl supportsLatest } } }").then((d) => d.sources.nodes),

  browse: (source, type, page, query) =>
    gql(
      `mutation($source: LongString!, $type: FetchSourceMangaType!, $page: Int!, $query: String) {
        fetchSourceManga(input: {source: $source, type: $type, page: $page, query: $query}) {
          hasNextPage mangas { ${CARD} } } }`,
      { source, type, page, query },
    ).then((d) => d.fetchSourceManga),

  extensions: () =>
    gql(`mutation { fetchExtensions(input: {}) { extensions {
      pkgName name lang versionName iconUrl isInstalled hasUpdate isObsolete } } }`).then(
      (d) => d.fetchExtensions.extensions,
    ),

  stores: () => gql("{ extensionStores { nodes { indexUrl name } } }").then((d) => d.extensionStores.nodes),

  addStore: (indexUrl) =>
    gql("mutation($indexUrl: String!) { addExtensionStore(input: {indexUrl: $indexUrl}) { clientMutationId } }", {
      indexUrl,
    }),

  removeStore: (indexUrl) =>
    gql("mutation($indexUrl: String!) { removeExtensionStore(input: {indexUrl: $indexUrl}) { clientMutationId } }", {
      indexUrl,
    }),

  /** Moves filtered repos saved with an older filter port to this launch's one. */
  fixStores: async () => {
    for (const { indexUrl } of await api.stores()) {
      const now = sfw.current(indexUrl);
      if (now === indexUrl) continue;
      await api.addStore(now);
      await api.removeStore(indexUrl);
    }
  },

  /** action: "install" | "update" | "uninstall" */
  extension: (id, action) =>
    gql(
      `mutation($id: String!) { updateExtension(input: {id: $id, patch: {${action}: true}}) { clientMutationId } }`,
      { id },
    ),

  manga: (id) =>
    gql(
      `query($id: Int!) { manga(id: $id) {
        id title author artist description genre status thumbnailUrl inLibrary initialized realUrl
        source { displayName } }
      chapters(condition: {mangaId: $id}, order: {by: SOURCE_ORDER, byType: DESC}) { nodes {
        id name chapterNumber scanlator uploadDate isRead lastPageRead pageCount sourceOrder } } }`,
      { id },
    ).then((d) => ({ ...d.manga, chapters: d.chapters })),

  refreshManga: (id) =>
    gql(
      `mutation($id: Int!) { fetchMangaAndChapters(input: {id: $id, fetchManga: true, fetchChapters: true}) {
        clientMutationId } }`,
      { id },
    ),

  setInLibrary: (id, inLibrary) =>
    gql("mutation($id: Int!, $v: Boolean!) { updateManga(input: {id: $id, patch: {inLibrary: $v}}) { clientMutationId } }", {
      id,
      v: inLibrary,
    }),

  pages: (chapterId) =>
    gql("mutation($id: Int!) { fetchChapterPages(input: {chapterId: $id}) { pages } }", { id: chapterId }).then(
      (d) => d.fetchChapterPages.pages.map(url),
    ),

  serverSettings: () =>
    gql(`{ aboutServer { version } settings {
      globalUpdateInterval updateMangas excludeUnreadChapters excludeNotStarted excludeCompleted
      autoDownloadNewChapters downloadAsCbz backupInterval } }`),

  setServerSettings: (patch) =>
    gql("mutation($s: PartialSettingsTypeInput!) { setSettings(input: {settings: $s}) { clientMutationId } }", {
      s: patch,
    }),

  clearImageCache: () =>
    gql("mutation { clearCachedImages(input: {cachedPages: true, cachedThumbnails: true}) { clientMutationId } }"),

  clearCookies: () => gql("mutation { clearCookiesAndCache(input: {}) { clientMutationId } }"),

  /** patch: { isRead?, lastPageRead?, isBookmarked? } */
  updateChapter: (id, patch) =>
    gql("mutation($id: Int!, $patch: UpdateChapterPatchInput!) { updateChapter(input: {id: $id, patch: $patch}) { clientMutationId } }", {
      id,
      patch,
    }),
};

// On Android the manga backend is Imu's own (MainActivity / MangaServer.kt): it answers these same
// calls by name, with the same shapes, so every page works unchanged. Its port and per-launch token
// come from the app. fixStores stays here: it only strings the other calls together.
const native = android && window.ImuManga;
if (native) SERVER = `http://127.0.0.1:${native.port()}`;
const rpc = (name) => async (...args) => {
  await ports;
  // Plain text, so the WebView sends it without a CORS preflight.
  const res = await fetch(`${SERVER}/rpc/${name}?t=${native.token()}`, { method: "POST", body: JSON.stringify(args) });
  if (!res.ok) throw new Error(await res.text());
  return res.json();
};
export const api = native ? new Proxy(gqlApi, { get: (t, k) => (k === "fixStores" ? t[k] : rpc(k)) }) : gqlApi;
