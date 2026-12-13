<script>
  import { api, cover } from "./api.js";
  import { go, push } from "./nav.svelte.js";
  import { settings } from "./settings.svelte.js";
  import { catalogs, catalog, recent, forgetWatched, progress, CINEMETA } from "./stremio.js";

  // Suwayomi's lastReadAt may be seconds or milliseconds; compare everything in ms.
  const ms = (t) => (+t < 1e12 ? +t * 1000 : +t);

  let reading = $state([]);
  api.library().then(
    (l) => (reading = l.filter((m) => +(m.lastReadChapter?.lastReadAt ?? 0) > 0)),
    () => {},
  );
  const seen = progress();
  let watched = $state(recent());
  // Manga taken off Continue: id -> the lastReadAt it was hidden at (reading it again brings it back).
  const HIDDEN = "imu-home-hidden";
  let hidden = $state(JSON.parse(localStorage.getItem(HIDDEN) ?? "{}"));

  function dismiss(a) {
    if (a.manga) {
      hidden = { ...hidden, [a.manga.id]: a.manga.lastReadChapter.lastReadAt };
      localStorage.setItem(HIDDEN, JSON.stringify(hidden));
    } else {
      forgetWatched(a.id);
      watched = recent();
    }
  }

  // Continue: manga you read and shows you played, newest first.
  let activity = $derived(
    [
      ...reading.filter((m) => hidden[m.id] !== m.lastReadChapter.lastReadAt).map((m) => ({
        key: `m${m.id}`,
        manga: m,
        at: ms(m.lastReadChapter.lastReadAt),
        title: m.title,
        img: cover(m),
        sub: m.lastReadChapter.chapterNumber > 0 ? `Ch. ${m.lastReadChapter.chapterNumber}` : m.lastReadChapter.name,
        kind: "Manga",
        open: () => push({ type: "manga", id: m.id }),
      })),
      ...watched.map((r) => {
        const p = seen[r.videoId];
        return {
          key: `s${r.id}`,
          id: r.id,
          at: r.at,
          title: r.name,
          img: r.poster,
          sub: r.episode != null ? `${r.season ? `S${r.season} · ` : ""}E${r.episode}` : r.itemType === "movie" ? "Movie" : r.title,
          kind: r.itemType === "movie" ? "Movie" : "Show",
          progress: p?.d ? p.t / p.d : 0,
          open: () => push({ type: "show", itemType: r.itemType, id: r.id }),
        };
      }),
    ]
      .sort((a, b) => b.at - a.at)
      .slice(0, 16),
  );

  // Rows from the addons: the first anime list, and Cinemeta's "New" series and movies.
  const all = catalogs();
  const browsable = all.filter((c) => c.browsable);
  const anime = browsable.find((c) => c.addon.manifest.id !== CINEMETA);
  // Cinemeta's "New" list needs a year: ask for the latest one it offers. "See all" opens Popular.
  function tvRow(title, type) {
    const top = browsable.find((c) => c.addon.manifest.id === CINEMETA && c.type === type);
    const year = all.find((c) => c.key === `${CINEMETA}/${type}/year`);
    const latest = year?.addon.manifest.catalogs.find((c) => c.id === "year" && c.type === type)
      ?.extra?.find((e) => e.name === "genre")?.options?.[0];
    return { title, c: latest ? year : top, extra: latest ? { genre: latest } : {}, all: top, label: latest ? `New in ${latest}` : null, tab: "tv", setting: "tvCatalog" };
  }
  // Your focus (from setup or Settings) goes first; anime is left out when it's turned off.
  const ORDER = { anime: ["anime", "tv", "movies"], tv: ["tv", "movies", "anime"], movies: ["movies", "tv", "anime"] };
  const byId = {
    anime: settings.showAnime && { title: "New anime", c: anime, tab: "anime", setting: "watchCatalog" },
    tv: tvRow("New TV shows", "series"),
    movies: tvRow("New movies", "movie"),
  };
  const rows = (ORDER[settings.focus] ?? ORDER.anime)
    .map((id) => byId[id])
    .filter((r) => r?.c)
    .map((r) => {
      const row = $state({ ...r, items: null, error: "" });
      catalog(r.c, r.extra).then(
        (got) => (row.items = got.slice(0, 20).map((m) => ({ ...m, type: m.type || r.c.type }))),
        (e) => ((row.error = e.message), (row.items = [])),
      );
      return row;
    });

  function seeAll(r) {
    settings[r.setting] = (r.all ?? r.c).key;
    go(r.tab);
  }

  const hour = new Date().getHours();
  const greeting = hour < 5 ? "Up late" : hour < 12 ? "Good morning" : hour < 18 ? "Good afternoon" : "Good evening";
</script>

<div class="scroll home">
  <div class="page-head"><h1>{greeting}</h1></div>

  {#if activity.length}
    <section class="section">
      <header><h2>Continue</h2><span class="muted">Your recent manga, shows and movies</span></header>
      <div class="row">
        {#each activity as a (a.key)}
          <div class="item">
          <button class="card" onclick={a.open} title={a.title}>
            <div class="poster">
              {#if a.img}<img src={a.img} alt="" loading="lazy" />{/if}
              <span class="kind">{a.kind}</span>
              {#if a.progress}<span class="bar"><i style="width: {Math.min(100, a.progress * 100)}%"></i></span>{/if}
            </div>
            <span class="name">{a.title}</span>
            {#if a.sub}<span class="sub">{a.sub}</span>{/if}
          </button>
          <button class="x" onclick={() => dismiss(a)} title="Remove from Continue" aria-label="Remove {a.title} from Continue">
            <svg viewBox="0 0 24 24"><path d="M6 6l12 12M18 6L6 18" /></svg>
          </button>
          </div>
        {/each}
      </div>
    </section>
  {/if}

  {#each rows as r (r.title)}
    <section class="section">
      <header>
        <h2>{r.title}</h2>
        <span class="muted">{r.label ?? r.c.name} · {r.c.addon.manifest.name}</span>
        <span class="grow"></span>
        <button class="ghost all" onclick={() => seeAll(r)}>See all</button>
      </header>
      {#if r.items === null}
        <div class="spinner"></div>
      {:else if r.error}
        <div class="muted pad">Couldn't load this list ({r.error}).</div>
      {:else}
        <div class="row">
          {#each r.items as m (m.id)}
            <button class="card" onclick={() => push({ type: "show", itemType: m.type, id: m.id })} title={m.name}>
              <div class="poster">{#if m.poster}<img src={m.poster} alt="" loading="lazy" />{/if}</div>
              <span class="name">{m.name}</span>
              {#if m.releaseInfo}<span class="sub">{m.releaseInfo}</span>{/if}
            </button>
          {/each}
        </div>
      {/if}
    </section>
  {/each}

  {#if !activity.length && !rows.length}
    <div class="empty">
      Nothing here yet. Add manga from <b>Browse</b>, or turn on the built-in addons in <b>Anime → Addons</b>.
    </div>
  {/if}
</div>

<style>
  .home { padding-bottom: 28px; }
  .section { margin-bottom: 14px; }
  /* One line at any width: the title and "See all" keep their size, the source name gives way. */
  .section header { display: flex; align-items: baseline; gap: 10px; padding: 0 var(--gutter) 10px; }
  h2 { margin: 0; font-size: 16px; font-weight: 600; white-space: nowrap; flex: none; }
  header .muted { font-size: 12px; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  header .all { flex: none; white-space: nowrap; }
  .grow { flex: 1; }
  .pad { padding: 4px var(--gutter) 14px; font-size: 13px; }

  .row { display: flex; gap: 14px; overflow-x: auto; padding: 2px var(--gutter) 12px; scroll-snap-type: x proximity; scroll-padding-inline: var(--gutter); }
  .row::-webkit-scrollbar { height: 8px; }
  .row::-webkit-scrollbar-thumb { background: var(--line); border-radius: 8px; }

  .card {
    flex: none; width: 138px; padding: 0; border: 0; background: none; text-align: left;
    display: flex; flex-direction: column; gap: 3px; scroll-snap-align: start; color: var(--text);
  }
  .card:hover { background: none; }
  .item { position: relative; flex: none; scroll-snap-align: start; }
  .x {
    position: absolute; top: 6px; right: 6px; width: 24px; height: 24px; padding: 0;
    display: grid; place-items: center; border: 0; border-radius: 50%;
    background: rgba(0, 0, 0, 0.65); color: #fff; opacity: 0; transition: opacity 0.12s;
  }
  .x svg { width: 14px; height: 14px; fill: none; stroke: currentColor; stroke-width: 2.4; stroke-linecap: round; }
  .item:hover .x, .x:focus-visible { opacity: 1; }
  @media (hover: none) { .x { opacity: 1; } } /* touch: no hover to reveal it */
  .x:hover { background: var(--danger); }
  .poster {
    position: relative; aspect-ratio: 2 / 3; border-radius: var(--radius); overflow: hidden;
    background: var(--chip); transition: transform 0.15s;
  }
  .card:hover .poster, .card:focus-visible .poster { transform: translateY(-2px); }
  .poster img { width: 100%; height: 100%; object-fit: cover; display: block; }
  .kind {
    position: absolute; top: 7px; left: 7px; font-size: 10px; font-weight: 700;
    padding: 3px 7px; border-radius: 8px; color: #fff; background: rgba(0, 0, 0, 0.6);
  }
  .bar { position: absolute; left: 7px; right: 7px; bottom: 7px; height: 4px; border-radius: 4px; background: rgba(0, 0, 0, 0.5); overflow: hidden; }
  .bar i { display: block; height: 100%; background: var(--accent); }
  .name { font-size: 13px; font-weight: 500; margin-top: 4px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .sub { font-size: 12px; color: var(--dim); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
</style>
