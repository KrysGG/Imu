<script>
  import { untrack } from "svelte";
  import { back, push } from "./nav.svelte.js";
  import { settings } from "./settings.svelte.js";
  import { meta as fetchMeta, progress } from "./stremio.js";

  let { itemType, id, active } = $props();

  let show = $state(null);
  let error = $state("");
  let season = $state(null);
  let seen = $state({});

  // A page's show never changes, so this runs once.
  untrack(() => fetchMeta(itemType, id)).then(
    (m) => {
      show = m;
      season = seasons[0] ?? null;
      // Open on the season of the next episode to watch.
      const next = nextUp();
      if (next?.season != null) season = next.season;
    },
    (e) => (error = e.message),
  );

  // Re-read progress when coming back from the player.
  $effect(() => {
    if (active) seen = progress();
  });

  // Movies have no video list: the title itself is the one video.
  let videos = $derived.by(() => {
    if (!show) return [];
    const v = show.videos?.length ? [...show.videos] : [{ id: show.id, title: show.name }];
    return v.sort((a, b) => (a.season ?? 0) - (b.season ?? 0) || (a.episode ?? 0) - (b.episode ?? 0));
  });
  // Season 0 is specials: list it last.
  let seasons = $derived(
    [...new Set(videos.map((v) => v.season).filter((s) => s != null))].sort((a, b) => (a || 1e9) - (b || 1e9)),
  );
  let inSeason = $derived(seasons.length > 1 ? videos.filter((v) => v.season === season) : videos);
  let listed = $derived(settings.episodeSortDesc ? [...inSeason].reverse() : inSeason);

  const watched = (v) => seen[v.id] && seen[v.id].t / seen[v.id].d > 0.9;
  const partial = (v) => seen[v.id] && !watched(v) ? seen[v.id].t / seen[v.id].d : 0;
  function nextUp() {
    const s = progress();
    const regular = videos.filter((v) => v.season !== 0);
    const last = regular.findLastIndex((v) => s[v.id]);
    if (last < 0) return regular[0] ?? videos[0];
    const v = regular[last];
    return s[v.id].t / s[v.id].d > 0.9 ? regular[last + 1] : v;
  }
  let next = $derived(show && seen ? nextUp() : null);

  const label = (v) =>
    v.episode != null ? `${v.season ? `S${v.season} · ` : ""}E${v.episode}` : "";
  const date = (d) => (d ? new Date(d).toLocaleDateString() : "");

  function play(v) {
    const playlist = videos.filter((x) => x.season !== 0 || v.season === 0);
    push({ type: "player", itemType, show: { id, name: show.name, poster: show.poster }, videos: playlist, videoId: v.id });
  }
</script>

<div class="scroll">
  {#if !show}
    <button class="ghost backbtn" onclick={back}>← Back</button>
    {#if error}<div class="error">{error}</div>{:else}<div class="spinner"></div>{/if}
  {:else}
    <div class="hero">
      {#if show.background || show.poster}
        <div class="backdrop" style="background-image: url({JSON.stringify(show.background || show.poster)})"></div>
      {/if}
      <button class="ghost backbtn" onclick={back} aria-label="Back">← Back</button>
      <div class="hero-inner">
        <div class="cover">{#if show.poster}<img src={show.poster} alt="" />{/if}</div>
        <div class="meta">
          <h1>{show.name}</h1>
          <div class="muted small">
            {[show.releaseInfo, show.runtime, show.imdbRating && `★ ${show.imdbRating}`].filter(Boolean).join(" · ")}
          </div>
          <div class="actions">
            {#if next}
              <button class="primary" onclick={() => play(next)}>
                ▶ {[seen[next.id] ? "Continue" : "Play", label(next)].filter(Boolean).join(" · ")}
              </button>
            {/if}
          </div>
          {#if show.genres?.length}
            <div class="genres">{#each show.genres as g}<span>{g}</span>{/each}</div>
          {/if}
          {#if show.description}<p class="desc">{show.description}</p>{/if}
        </div>
      </div>
    </div>

    {#if show.videos?.length}
      <div class="eps">
        <div class="ep-head">
          <h2>{listed.length} episodes</h2>
          {#if seasons.length > 1}
            <select bind:value={season}>
              {#each seasons as s}<option value={s}>{s === 0 ? "Specials" : `Season ${s}`}</option>{/each}
            </select>
          {/if}
          {#if listed.length > 1}
            <button
              class="sort"
              onclick={() => (settings.episodeSortDesc = !settings.episodeSortDesc)}
              title={settings.episodeSortDesc ? "Newest first" : "Oldest first"}
              aria-label="Sort episodes: {settings.episodeSortDesc ? 'newest first' : 'oldest first'}"
            >
              <svg width="16" height="16" viewBox="0 0 16 16" aria-hidden="true">
                <path class:lit={!settings.episodeSortDesc} d="M5 13V3M2 6l3-3 3 3" />
                <path class:lit={settings.episodeSortDesc} d="M11 3v10M8 10l3 3 3-3" />
              </svg>
              Sort
            </button>
          {/if}
        </div>
        {#each listed as v (v.id)}
          <div class="ep" class:done={watched(v)} role="button" tabindex="0" onclick={() => play(v)} onkeydown={(e) => e.key === "Enter" && play(v)}>
            <div class="thumb">
              {#if v.thumbnail}<img src={v.thumbnail} alt="" loading="lazy" />{/if}
              {#if partial(v)}<div class="bar" style="width: {partial(v) * 100}%"></div>{/if}
            </div>
            <div class="ep-main">
              <div class="ep-name">
                <span class="num">{label(v)}</span>
                {v.title || v.name || `Episode ${v.episode}`}
                {#if watched(v)}<span class="check">✓</span>{/if}
              </div>
              {#if v.overview}<div class="ep-sub clamp">{v.overview}</div>{/if}
              <div class="ep-sub">{date(v.released)}</div>
            </div>
          </div>
        {/each}
      </div>
    {/if}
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

  .eps { padding: 20px var(--gutter) 40px; display: flex; flex-direction: column; gap: 4px; }
  .ep-head { display: flex; align-items: center; gap: 12px; margin-bottom: 10px; }
  .sort {
    display: inline-flex; align-items: center; gap: 6px; flex: none; margin-left: auto;
    height: 30px; padding: 0 10px;
    border-radius: 8px; font-size: 13px; font-weight: 500;
    color: var(--dim); background: var(--panel); border: 1px solid var(--line);
  }
  .sort:hover { color: var(--text); border-color: var(--accent); background: var(--panel); }
  .sort svg { flex: none; fill: none; stroke: currentColor; stroke-width: 1.6; stroke-linecap: round; stroke-linejoin: round; }
  .sort .lit { stroke: var(--accent); stroke-width: 2; }
  .ep {
    display: flex; gap: 16px; align-items: center;
    padding: 8px; border-radius: 10px; cursor: pointer;
  }
  .ep:hover { background: var(--panel); }
  .thumb {
    position: relative; width: 168px; aspect-ratio: 16 / 9; flex: none;
    border-radius: 8px; overflow: hidden; background: var(--raised);
  }
  .thumb img { width: 100%; height: 100%; object-fit: cover; }
  .bar { position: absolute; left: 0; bottom: 0; height: 3px; background: var(--accent); }
  .ep-main { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 3px; }
  .ep-name { font-weight: 500; }
  .num { color: var(--accent); margin-right: 6px; font-variant-numeric: tabular-nums; }
  .check { color: var(--accent); margin-left: 6px; }
  .ep.done .ep-name { color: var(--faint); }
  .ep-sub { font-size: 12px; color: var(--faint); }
  .clamp { display: -webkit-box; -webkit-line-clamp: 2; line-clamp: 2; -webkit-box-orient: vertical; overflow: hidden; }
  /* Phone width: cover above the details, so the title gets the full width. */
  @media (max-width: 599px) {
    .hero-inner { flex-direction: column; gap: 16px; }
  }
</style>
