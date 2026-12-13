<script>
  import { api } from "./api.js";
  import { nav, go } from "./nav.svelte.js";
  import { settings } from "./settings.svelte.js";
  import MangaGrid from "./MangaGrid.svelte";

  const SHELF_NAMES = ["Reading", "Backlog"];

  let mangas = $state(null);
  let noRepos = $state(false); // no extension repository yet: nothing to find manga with
  api.stores().then((s) => (noRepos = !s.length), () => {});
  let shelves = $state([]); // Suwayomi categories backing the Reading and Backlog tabs
  let error = $state("");
  let filter = $state("");
  let updating = $state(false);

  // Shelves are ordinary Suwayomi categories, so they survive backups and show up in other clients.
  async function ensureShelves() {
    const cats = await api.categories();
    for (const name of SHELF_NAMES) if (!cats.some((c) => c.name === name)) cats.push(await api.createCategory(name));
    shelves = SHELF_NAMES.map((n) => cats.find((c) => c.name === n));
  }

  const load = () => api.library().then((m) => (mangas = m), (e) => (error = e.message));

  // Reload whenever the library comes back into view (a manga may have been added or read).
  $effect(() => {
    if (!nav.stack.length) load();
  });
  ensureShelves().catch((e) => (error = e.message));

  async function update() {
    updating = true;
    try {
      await api.updateLibrary();
      // The update runs on the server in the background; pick up new chapters as they land.
      setTimeout(load, 4000);
      setTimeout(() => ((updating = false), load()), 12000);
    } catch (e) {
      error = e.message;
      updating = false;
    }
  }

  async function send(m, target) {
    try {
      if (target === "remove") {
        await api.setInLibrary(m.id, false);
      } else {
        if (!m.inLibrary) await api.setInLibrary(m.id, true); // read, not yet added (Android's Recent)
        const ids = shelves.map((s) => s.id);
        // A title sits on one shelf at a time.
        await api.setCategories(m.id, target == null ? [] : [target], ids.filter((id) => id !== target));
      }
      await load();
    } catch (e) {
      error = e.message;
    }
  }

  const lastRead = (m) => +(m.lastReadChapter?.lastReadAt ?? 0);
  const onShelf = (m, s) => m.categories.nodes.some((c) => c.id === s.id);
  const SORTS = {
    title: (a, b) => a.title.localeCompare(b.title),
    unread: (a, b) => b.unreadCount - a.unreadCount || a.title.localeCompare(b.title),
    recent: (a, b) => +b.inLibraryAt - +a.inLibraryAt,
  };

  let tab = $derived(settings.libraryTab);
  let shelf = $derived(shelves.find((s) => s?.name === tab));
  let counts = $derived(Object.fromEntries(shelves.filter(Boolean).map((s) => [s.name, mangas?.filter((m) => onShelf(m, s)).length ?? 0])));

  let shown = $derived.by(() => {
    const f = filter.trim().toLowerCase();
    let list = (mangas ?? []).filter((m) => m.title.toLowerCase().includes(f));
    if (shelf) return list.filter((m) => onShelf(m, shelf)).sort(SORTS[settings.librarySort] ?? SORTS.title);
    // Recent: what you read last first, then what you added last.
    return list.sort((a, b) => lastRead(b) - lastRead(a) || +b.inLibraryAt - +a.inLibraryAt);
  });
</script>

<div class="scroll">
  <div class="page-head">
    <h1>Library</h1>
    <div class="tabs">
      {#each [["Recent", "Recent"], ...SHELF_NAMES.map((n) => [n, n])] as [id, label]}
        <button class:on={tab === id} onclick={() => (settings.libraryTab = id)}>
          {label}
          {#if id !== "Recent" && counts[id]}<span class="n">{counts[id]}</span>{/if}
        </button>
      {/each}
    </div>
    <span class="grow"></span>
    <input placeholder="Filter library" bind:value={filter} />
    {#if shelf}
      <select bind:value={settings.librarySort} title="Sort">
        <option value="title">A–Z</option>
        <option value="unread">Most unread</option>
        <option value="recent">Recently added</option>
      </select>
    {/if}
    <button onclick={update} disabled={updating}>{updating ? "Checking…" : "Check for new chapters"}</button>
  </div>
  {#if error}<div class="error">{error}</div>{/if}
  {#if noRepos}
    <div class="notice">
      <b>To see manga, add a repository in Extensions.</b> Then install a source and add titles from Browse.
      <button onclick={() => ((settings.extTab = "repos"), go("extensions"))}>Open Extensions</button>
    </div>
  {/if}
  {#if !mangas}
    <div class="spinner"></div>
  {:else if !mangas.length}
    <div class="empty">
      Your library is empty.<br />Add a repository in <b>Extensions</b>, install a source, then add manga from <b>Browse</b>.
    </div>
  {:else if !shown.length}
    <div class="empty">
      {#if filter}Nothing matches “{filter}”.
      {:else}Nothing on your {tab} shelf yet.<br />Hover a cover and choose <b>Send to</b>.{/if}
    </div>
  {:else}
    <MangaGrid mangas={shown} shelves={shelves.filter(Boolean)} onsend={send} />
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
    padding: 3px 6px; border-radius: 10px;
    background: var(--chip); color: var(--dim);
  }
  .on .n { background: var(--accent); color: #fff; }
</style>
