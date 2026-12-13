<script>
  import { api, cover } from "./api.js";
  import { back, push } from "./nav.svelte.js";
  import { settings } from "./settings.svelte.js";

  let { id, active } = $props();

  let manga = $state(null);
  let error = $state("");
  let refreshing = $state(false);
  let fetchedOnce = false;

  async function load() {
    try {
      manga = await api.manga(id);
      // Never opened before: pull details and chapters from the source once.
      if (!fetchedOnce && (!manga.initialized || !manga.chapters.nodes.length)) await refresh();
    } catch (e) {
      error = e.message;
    }
  }

  async function refresh() {
    fetchedOnce = true;
    refreshing = true;
    error = "";
    try {
      await api.refreshManga(id);
      manga = await api.manga(id);
    } catch (e) {
      error = e.message;
    } finally {
      refreshing = false;
    }
  }

  // Load on open, and again when coming back from the reader so read marks are current.
  $effect(() => {
    if (active) load();
  });

  // Newest first for display; reading order is the reverse.
  let chapters = $derived(manga?.chapters.nodes ?? []);
  let ordered = $derived([...chapters].reverse());
  let next = $derived(ordered.find((c) => !c.isRead));
  let listed = $derived(settings.chapterSortDesc ? chapters : ordered);

  function read(chapter) {
    push({ type: "reader", manga: { id, title: manga.title }, chapters: ordered, chapterId: chapter.id });
  }

  async function toggleLibrary() {
    await api.setInLibrary(id, !manga.inLibrary);
    manga.inLibrary = !manga.inLibrary;
  }

  async function toggleRead(c, e) {
    e.stopPropagation();
    await api.updateChapter(c.id, { isRead: !c.isRead, lastPageRead: 0 });
    c.isRead = !c.isRead;
    c.lastPageRead = 0;
  }

  const date = (ms) => (+ms ? new Date(+ms).toLocaleDateString() : "");
  const status = (s) => (s && s !== "UNKNOWN" ? s[0] + s.slice(1).toLowerCase().replaceAll("_", " ") : "");
</script>

<div class="scroll">
  {#if !manga}
    {#if error}<div class="error">{error}</div>{:else}<div class="spinner"></div>{/if}
  {:else}
    <div class="hero">
      {#if manga.thumbnailUrl}
        <div class="backdrop" style="background-image: url({JSON.stringify(cover(manga))})"></div>
      {/if}
      <button class="ghost backbtn" onclick={back} aria-label="Back">← Back</button>
      <div class="hero-inner">
        <div class="cover">{#if manga.thumbnailUrl}<img src={cover(manga)} alt="" />{/if}</div>
        <div class="meta">
          <h1>{manga.title}</h1>
          <div class="muted">
            {[manga.author, manga.artist !== manga.author && manga.artist].filter(Boolean).join(" · ")}
          </div>
          <div class="muted small">
            {[status(manga.status), manga.source?.displayName].filter(Boolean).join(" · ")}
          </div>
          <div class="actions">
            {#if chapters.length}
              <button class="primary" onclick={() => read(next ?? ordered[0])}>
                {next ? (next.lastPageRead > 0 ? "Continue" : ordered[0] === next ? "Start reading" : "Continue") : "Read again"}
                {#if next}· {next.name}{/if}
              </button>
            {/if}
            <button onclick={toggleLibrary}>{manga.inLibrary ? "✓ In library" : "+ Add to library"}</button>
            <button class="ghost" onclick={refresh} disabled={refreshing}>{refreshing ? "Refreshing…" : "Refresh"}</button>
          </div>
          {#if manga.genre?.length}
            <div class="genres">{#each manga.genre as g}<span>{g}</span>{/each}</div>
          {/if}
          {#if manga.description}<p class="desc">{manga.description}</p>{/if}
        </div>
      </div>
    </div>

    {#if error}<div class="error">{error}</div>{/if}

    <div class="chapters">
      <div class="ch-head">
        <h2>{chapters.length} chapters</h2>
        {#if chapters.length > 1}
          <button
            class="sort"
            onclick={() => (settings.chapterSortDesc = !settings.chapterSortDesc)}
            title={settings.chapterSortDesc ? "Newest first" : "Oldest first"}
            aria-label="Sort chapters: {settings.chapterSortDesc ? 'newest first' : 'oldest first'}"
          >
            <svg width="16" height="16" viewBox="0 0 16 16" aria-hidden="true">
              <path class:lit={!settings.chapterSortDesc} d="M5 13V3M2 6l3-3 3 3" />
              <path class:lit={settings.chapterSortDesc} d="M11 3v10M8 10l3 3 3-3" />
            </svg>
            Sort
          </button>
        {/if}
      </div>
      {#if refreshing && !chapters.length}<div class="spinner"></div>{/if}
      {#each listed as c (c.id)}
        <div class="ch" class:read={c.isRead} role="button" tabindex="0" onclick={() => read(c)} onkeydown={(e) => e.key === "Enter" && read(c)}>
          <div class="ch-main">
            <div class="ch-name">{c.name}</div>
            <div class="ch-sub">
              {[date(c.uploadDate), c.scanlator].filter(Boolean).join(" · ")}
              {#if !c.isRead && c.lastPageRead > 0}<span class="progress">· Page {c.lastPageRead + 1}</span>{/if}
            </div>
          </div>
          <button class="ghost mark" onclick={(e) => toggleRead(c, e)} title={c.isRead ? "Mark unread" : "Mark read"}>
            {c.isRead ? "↺" : "✓"}
          </button>
        </div>
      {/each}
    </div>
  {/if}
</div>

<style>
  .hero { position: relative; overflow: hidden; border-bottom: 1px solid var(--line); }
  .backdrop {
    position: absolute; inset: -40px;
    background-size: cover; background-position: center;
    filter: blur(40px) brightness(var(--hero-dim)) saturate(1.3);
    opacity: var(--hero-opacity);
  }
  .backbtn { position: relative; margin: 14px 0 0 18px; }
  .hero-inner { position: relative; display: flex; gap: 28px; padding: 14px var(--gutter) 28px; }
  .cover {
    /* align-self: otherwise the row stretches it to the description's height, cropping the art */
    width: 200px; flex: none; aspect-ratio: 2 / 3; align-self: flex-start;
    border-radius: var(--radius); overflow: hidden;
    background: var(--raised); box-shadow: 0 12px 30px rgba(0, 0, 0, 0.5);
  }
  .cover img { width: 100%; height: 100%; object-fit: cover; }
  .meta { display: flex; flex-direction: column; gap: 6px; min-width: 0; padding-top: 4px; }
  .meta h1 { font-size: 26px; }
  .small { font-size: 13px; }
  .actions { display: flex; flex-wrap: wrap; gap: 8px; margin: 10px 0 4px; }
  .genres { display: flex; flex-wrap: wrap; gap: 6px; }
  .genres span { font-size: 12px; padding: 2px 10px; border-radius: 20px; background: var(--chip); }
  .desc { color: color-mix(in srgb, var(--text) 82%, transparent); white-space: pre-line; max-width: 820px; margin: 6px 0 0; user-select: text; }

  .chapters { padding: 20px var(--gutter) 40px; display: flex; flex-direction: column; gap: 2px; }
  .ch-head { display: flex; align-items: center; gap: 10px; margin-bottom: 10px; }
  .sort {
    display: inline-flex; align-items: center; gap: 6px; flex: none;
    height: 30px; padding: 0 10px;
    border-radius: 8px; font-size: 13px; font-weight: 500;
    color: var(--dim); background: var(--panel); border: 1px solid var(--line);
  }
  .sort:hover { color: var(--text); border-color: var(--accent); background: var(--panel); }
  .sort svg { flex: none; fill: none; stroke: currentColor; stroke-width: 1.6; stroke-linecap: round; stroke-linejoin: round; }
  .sort .lit { stroke: var(--accent); stroke-width: 2; }
  .ch {
    display: flex; align-items: center; gap: 12px;
    padding: 10px 14px; border-radius: 8px; cursor: pointer;
  }
  .ch:hover { background: var(--panel); }
  .ch.read .ch-name { color: var(--faint); }
  .ch-main { flex: 1; min-width: 0; }
  .ch-name { font-weight: 500; }
  .ch-sub { font-size: 12px; color: var(--faint); }
  .progress { color: var(--accent); }
  .mark { opacity: 0; padding: 4px 10px; }
  .ch:hover .mark { opacity: 1; }
  @media (hover: none) { .mark { opacity: 1; } }
  /* Phone width: cover above the details, so the title gets the full width. */
  @media (max-width: 599px) {
    .hero-inner { flex-direction: column; gap: 16px; }
  }
</style>
