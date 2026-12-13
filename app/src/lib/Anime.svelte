<script>
  import { untrack } from "svelte";
  import { go, push } from "./nav.svelte.js";
  import { settings } from "./settings.svelte.js";
  import { addAddon, removeAddon, catalogs, catalog, isDefault, setAddonOn, CINEMETA, TORRENTIO, DEBRIDS, torrentioDebrid, configureTorrentio } from "./stremio.js";
  import MangaGrid from "./MangaGrid.svelte";

  // One page for both sections: "anime" lists every addon's catalogs except Cinemeta's (and keeps
  // the Addons tab); "tv" lists Cinemeta's series and movie catalogs.
  let { section = "anime" } = $props();
  const tv = untrack(() => section) === "tv"; // each section is its own instance
  const catalogKey = tv ? "tvCatalog" : "watchCatalog";
  const inSection = (c) => (tv ? c.addon.manifest.id === CINEMETA : c.addon.manifest.id !== CINEMETA);

  let addonUrl = $state("");
  let adding = $state(false);
  let error = $state("");
  let badLogo = $state({}); // addon urls whose logo failed to load (e.g. hotlink-blocked)
  let query = $state("");
  let cfg = $state(null); // Torrentio settings being edited: { url, service, key, saving }
  let searched = $state(""); // the term the current results are for
  let items = $state([]);
  let loading = $state(false);
  let more = $state(false);
  let gen = 0; // drops results from a catalog/search that was replaced while in flight

  let tab = $derived(tv ? "discover" : settings.watchTab);
  // The dropdown lists catalogs you can browse; searching goes to a catalog that supports it
  // (addons often keep search in its own catalog). Ones that do neither are for Stremio's own use.
  let all = $derived(catalogs().filter(inSection));
  let browsable = $derived(all.filter((c) => c.browsable));
  let current = $derived(browsable.find((c) => c.key === settings[catalogKey]) ?? browsable[0]);
  // "Anime Seasons" exists as a series and a movie list: say which, and whose when it's ambiguous.
  const TYPES = { series: "Series", movie: "Movies", anime: "Anime" };
  const label = (c) => {
    const twins = browsable.filter((b) => b.name === c.name);
    const many = new Set(browsable.map((b) => b.addon.url)).size > 1;
    const kind = twins.some((b) => b.type !== c.type) ? ` · ${TYPES[c.type] ?? c.type}` : "";
    return `${c.name}${kind}${many ? ` (${c.addon.manifest.name})` : ""}`;
  };
  let searchable = $derived(all.filter((c) => c.search));
  let searchIn = $derived(
    (current?.search && current) ||
      searchable.find((c) => c.addon === current?.addon && c.type === current?.type) ||
      searchable.find((c) => c.addon === current?.addon) ||
      searchable[0] ||
      // No anime addon can search (Animes' season can't): Cinemeta's series search finds anime too,
      // with the IMDb ids stream addons expect.
      (!tv && catalogs().find((c) => c.search && c.type === "series" && c.addon.manifest.id === CINEMETA)),
  );

  async function load(reset) {
    const c = searched ? searchIn : current;
    if (!c || (loading && !reset)) return;
    const mine = reset ? ++gen : gen;
    if (reset) {
      items = [];
      more = false;
    }
    loading = true;
    error = "";
    try {
      const got = await catalog(c, { search: searched || null, skip: items.length || null });
      if (mine !== gen) return;
      const seen = new Set(items.map((m) => m.id));
      items.push(...got.filter((m) => !seen.has(m.id)).map((m) => ({ ...m, type: m.type || c.type })));
      more = c.skip && !searched && got.length > 0;
    } catch (e) {
      if (mine === gen) error = e.message;
    } finally {
      if (mine === gen) loading = false;
    }
  }

  // Reload when the catalog changes (or addons change underneath it).
  $effect(() => {
    current?.key;
    untrack(() => {
      query = searched = "";
      load(true);
    });
  });

  function search(e) {
    e.preventDefault();
    searched = query.trim();
    load(true);
  }

  async function add(e) {
    e.preventDefault();
    if (!addonUrl.trim()) return;
    adding = true;
    error = "";
    try {
      await addAddon(addonUrl);
      addonUrl = "";
    } catch (e) {
      error = e.message;
    } finally {
      adding = false;
    }
  }

  async function saveCfg(e, a) {
    e.preventDefault();
    cfg.saving = true;
    error = "";
    try {
      await configureTorrentio(a, cfg.service, cfg.key);
      cfg = null;
    } catch (err) {
      error = err.message;
      cfg.saving = false;
    }
  }

  const cards = $derived(items.map((m) => ({ id: m.id, title: m.name, thumbnailUrl: m.poster, type: m.type })));
  const open = (m) => push({ type: "show", itemType: m.type, id: m.id });
  const resources = (a) =>
    [...new Set(a.manifest.resources.map((r) => (typeof r === "string" ? r : r.name)))].join(", ");
</script>

<div class="scroll" onscroll={(e) => {
  const el = e.currentTarget;
  if (more && el.scrollTop + el.clientHeight > el.scrollHeight - 600) load(false);
}}>
  <div class="page-head">
    <h1>{tv ? "TV & Movies" : "Anime"}</h1>
    {#if !tv}<div class="tabs">
      <button class:on={tab === "discover"} onclick={() => (settings.watchTab = "discover")}>Discover</button>
      <button class:on={tab === "addons"} onclick={() => (settings.watchTab = "addons")}>
        Addons
        {#if settings.stremioAddons.length}<span class="n">{settings.stremioAddons.length}</span>{/if}
      </button>
    </div>{/if}
    <span class="grow"></span>
    {#if tab === "discover"}
      {#if searchIn}
        <form onsubmit={search}><input type="search" placeholder={tv ? "Search shows & movies" : "Search anime"} bind:value={query} /></form>
      {/if}
      {#if browsable.length > 1}<select value={current?.key} onchange={(e) => (settings[catalogKey] = e.currentTarget.value)}>
        {#each browsable as c (c.key)}
          <option value={c.key}>{label(c)}</option>
        {/each}
      </select>{/if}
    {/if}
  </div>

  {#if error}<div class="error">{error}</div>{/if}

  {#if tab === "addons"}
    <form class="add" onsubmit={add}>
      <input placeholder="Addon manifest URL (…/manifest.json)" bind:value={addonUrl} />
      <button type="submit" disabled={adding}>{adding ? "Adding…" : "Add addon"}</button>
    </form>
    {#if !settings.stremioAddons.some((a) => !a.off && a.manifest.resources.some((r) => (r.name ?? r) === "stream"))}
      <div class="notice">
        <b>Nothing to play yet.</b> The built-in addons only list titles and episodes. To watch, add a
        <b>stream addon</b>, such as a torrent-scraper addon like Torrentio. Imu plays torrent results in its sandboxed engine.
        For the best results, link the addon to a debrid service like Real-Debrid: you get faster starts, no waiting on peers, and more formats.
        Imu doesn't host or provide any content. You're responsible for the addons you add.
      </div>
    {/if}
    {#if !settings.stremioAddons.length}
      <div class="empty">
        No addons yet. Paste a Stremio-compatible addon's manifest URL above.<br />
        Catalog addons fill Discover; stream addons supply the video when you pick an episode.
      </div>
    {:else}
      <div class="list">
        {#each settings.stremioAddons as a (a.url)}
          <div class="row" class:off={a.off}>
            {#if a.manifest.logo && !badLogo[a.url]}
              <img src={a.manifest.logo} alt="" onerror={() => (badLogo[a.url] = true)} />
            {:else}<div class="logo">{a.manifest.name?.[0] ?? "?"}</div>{/if}
            <div class="info">
              <div class="name">
                {a.manifest.name} <span class="muted ver">v{a.manifest.version}</span>
                {#if isDefault(a)}<span class="tag">Built in</span>{/if}
                {#if a.manifest.id === TORRENTIO}<span class="tag">{DEBRIDS[torrentioDebrid(a).service] ?? "Torrents"}</span>{/if}
              </div>
              <div class="muted meta">{resources(a)} · {(a.manifest.types ?? []).join(", ")}</div>
              {#if a.manifest.description}<div class="muted meta desc">{a.manifest.description}</div>{/if}
            </div>
            {#if a.manifest.id === TORRENTIO}
              <button class="ghost" onclick={() => (cfg = cfg?.url === a.url ? null : { url: a.url, ...torrentioDebrid(a), saving: false })}>Configure</button>
            {/if}
            {#if !isDefault(a)}
              <button class="ghost del" onclick={() => confirm(`Remove ${a.manifest.name}?`) && removeAddon(a)}>Remove</button>
            {/if}
            <input
              type="checkbox"
              class="switch"
              checked={!a.off}
              onchange={(e) => setAddonOn(a, e.currentTarget.checked)}
              aria-label="{a.off ? 'Turn on' : 'Turn off'} {a.manifest.name}"
              title={a.off ? "Off: not used for lists, details or streams" : "On"}
            />
          </div>
          {#if cfg?.url === a.url}
            <form class="cfg" onsubmit={(e) => saveCfg(e, a)}>
              <select bind:value={cfg.service}>
                <option value="">No debrid: play torrents in Imu</option>
                {#each Object.entries(DEBRIDS) as [k, n] (k)}<option value={k}>{n}</option>{/each}
              </select>
              {#if cfg.service}
                <input type="password" autocomplete="off" placeholder="{DEBRIDS[cfg.service]} API key" bind:value={cfg.key} />
              {/if}
              <button type="submit" disabled={cfg.saving || (cfg.service && !cfg.key.trim())}>{cfg.saving ? "Saving…" : "Save"}</button>
              <div class="muted meta hint">
                {cfg.service ? "Find the key in your debrid account (Real-Debrid: real-debrid.com/apitoken). It's kept on this PC and only sent to Torrentio." : "Torrent results play through Imu's sandboxed engine (desktop app only)."}
              </div>
            </form>
          {/if}
        {/each}
      </div>
    {/if}
  {:else if !browsable.length && !searchIn}
    <div class="empty">
      {#if tv}TV shows and movies come from the Cinemeta addon, which is switched off.
      {:else}{settings.stremioAddons.length ? "Your addons have no catalogs to browse." : "Add an addon to start browsing."}{/if}
      <br /><button class="go" onclick={() => ((settings.watchTab = "addons"), tv && go("anime"))}>Manage addons</button>
    </div>
  {:else}
    {#if searched}
      <div class="muted for">
        Results for “{searched}” <button class="ghost" onclick={() => { query = searched = ""; load(true); }}>Clear</button>
      </div>
    {/if}
    {#if cards.length}
      <MangaGrid mangas={cards} onopen={open} />
    {:else if !loading}
      <div class="empty">
        {!current && !searched ? "Search to find something to watch." : "Nothing here."}
      </div>
    {/if}
    {#if loading}<div class="spinner"></div>{/if}
  {/if}
</div>

<style>
  .tabs {
    display: flex; gap: 2px; margin-left: 12px;
    background: var(--panel); border: 1px solid var(--line); border-radius: 11px; padding: 3px;
  }
  .tabs button {
    display: flex; align-items: center; gap: 7px;
    border: 0; background: none; border-radius: 8px;
    padding: 5px 14px; color: var(--dim); font-weight: 500;
  }
  .tabs button:hover { color: var(--text); background: none; }
  .tabs button.on { background: var(--accent-soft); color: var(--text); }
  .n {
    font-size: 11px; font-weight: 700; line-height: 1;
    padding: 3px 6px; border-radius: 10px; background: var(--chip); color: var(--dim);
  }
  .on .n { background: var(--accent); color: #fff; }
  select { max-width: 320px; }
  /* Cover screen: tabs, then search and the catalog picker each across the full width. */
  @media (max-width: 599px) {
    .page-head form, .page-head select { flex-basis: 100%; max-width: none; }
    .page-head input[type="search"] { width: 100%; }
    .add { flex-wrap: wrap; }
    .add button { flex-basis: 100%; }
  }

  .add { display: flex; gap: 8px; padding: 0 var(--gutter) 8px; }
  .add input { flex: 1; }
  .list { display: flex; flex-direction: column; gap: 6px; padding: 8px var(--gutter) 28px; }
  .row {
    display: flex; align-items: center; gap: 14px;
    padding: 10px 14px; background: var(--panel);
    border: 1px solid var(--line); border-radius: var(--radius);
  }
  .row.off > :not(.switch) { opacity: 0.45; }
  .logo { display: grid; place-items: center; font-weight: 700; color: var(--dim); }
  .tag { font-size: 11px; font-weight: 600; padding: 1px 7px; border-radius: 10px; margin-left: 4px; background: var(--chip); color: var(--dim); vertical-align: 1px; }
  .row img, .logo { width: 40px; height: 40px; border-radius: 8px; object-fit: contain; background: var(--chip); flex: none; }
  .info { flex: 1; min-width: 0; }
  .name { font-weight: 500; }
  .ver, .meta { font-size: 12px; }
  .desc { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .del:hover { color: var(--danger); }
  .for { padding: 0 var(--gutter); font-size: 13px; }
  .go { margin-top: 14px; }
  .cfg {
    display: flex; flex-wrap: wrap; align-items: center; gap: 8px;
    margin: -2px 0 4px 54px; padding: 10px 14px;
    background: var(--panel); border: 1px solid var(--line); border-radius: var(--radius);
  }
  .cfg input { flex: 1; min-width: 200px; }
  .hint { flex-basis: 100%; }
</style>
