<script>
  import { api, url } from "./api.js";
  import { back } from "./nav.svelte.js";
  import MangaGrid from "./MangaGrid.svelte";

  let { source } = $props();

  let mode = $state("POPULAR");
  let query = $state("");
  let mangas = $state([]);
  let page = 0;
  let hasNext = $state(true);
  let loading = $state(false);
  let error = $state("");
  let gen = 0; // drops results from a search that was replaced while in flight

  async function more() {
    if (loading || !hasNext) return;
    loading = true;
    const mine = gen;
    try {
      const r = await api.browse(source.id, mode, page + 1, mode === "SEARCH" ? query : null);
      if (mine !== gen) return;
      page++;
      hasNext = r.hasNextPage;
      const seen = new Set(mangas.map((m) => m.id));
      mangas.push(...r.mangas.filter((m) => !seen.has(m.id)));
    } catch (e) {
      if (mine === gen) {
        error = e.message;
        hasNext = false;
      }
    } finally {
      if (mine === gen) loading = false;
    }
  }

  function reset(m) {
    mode = m;
    gen++;
    page = 0;
    mangas = [];
    hasNext = true;
    loading = false;
    error = "";
    more();
  }

  function search(e) {
    e.preventDefault();
    reset(query.trim() ? "SEARCH" : "POPULAR");
  }

  // Load the next page when the bottom sentinel scrolls into view.
  function sentinel(node) {
    const io = new IntersectionObserver((es) => es[0].isIntersecting && more(), { rootMargin: "600px" });
    io.observe(node);
    return { destroy: () => io.disconnect() };
  }

  more();
</script>

<div class="scroll">
  <div class="page-head">
    <button class="ghost" onclick={back} aria-label="Back">←</button>
    <img src={url(source.iconUrl)} alt="" />
    <h1>{source.displayName}</h1>
    <span class="grow"></span>
    <div class="seg">
      <button class:on={mode === "POPULAR"} onclick={() => reset("POPULAR")}>Popular</button>
      {#if source.supportsLatest}
        <button class:on={mode === "LATEST"} onclick={() => reset("LATEST")}>Latest</button>
      {/if}
    </div>
    <form onsubmit={search}><input placeholder="Search {source.displayName}" bind:value={query} /></form>
  </div>
  {#if error}<div class="error">{error}</div>{/if}
  <MangaGrid {mangas} />
  {#if loading}<div class="spinner"></div>{/if}
  {#if !loading && !mangas.length && !error}<div class="empty">Nothing found.</div>{/if}
  {#if hasNext && !loading}<div use:sentinel style="height:1px"></div>{/if}
</div>

<style>
  .page-head img { width: 32px; height: 32px; border-radius: 8px; }
  .seg { display: flex; background: var(--panel); border: 1px solid var(--line); border-radius: 9px; padding: 3px; }
  .seg button { border: 0; background: none; padding: 5px 12px; border-radius: 6px; color: var(--dim); }
  .seg button.on { background: var(--hover); color: var(--text); }
  input { width: 240px; }
</style>
