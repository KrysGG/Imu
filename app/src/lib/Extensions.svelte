<script>
  import { api, url, sfw as filtered } from "./api.js";
  import { settings } from "./settings.svelte.js";

  let exts = $state(null);
  let stores = $state([]);
  let error = $state("");
  let repo = $state("");
  let sfw = $state(true);
  let repoBusy = $state("");
  let filter = $state("");
  let lang = $state(localStorage.getItem("ext-lang") ?? "en");
  let busy = $state({});
  let updatingAll = $state(false);

  async function load() {
    error = "";
    try {
      [stores, exts] = await Promise.all([api.stores(), api.extensions()]);
    } catch (e) {
      error = e.message;
      exts ??= [];
    }
  }
  load();

  // Imu's local filter (src-tauri/src/sfw.rs) serves a repo's index minus its NSFW-rated extensions.
  const upstream = filtered.upstream;
  const disabled = (u) => settings.disabledRepos.some((r) => r.indexUrl === u);

  async function repoAction(indexUrl, fn) {
    repoBusy = indexUrl;
    error = "";
    try {
      await fn();
      await load(); // re-fetches extensions, so the list follows the repos
    } catch (e) {
      error = e.message;
    } finally {
      repoBusy = "";
    }
  }

  function addRepo(e) {
    e.preventDefault();
    let u = repo.trim();
    if (!u) return;
    if (sfw && !filtered.is(u)) u = filtered.wrap(u);
    repoAction(u, async () => {
      await api.addStore(u);
      settings.disabledRepos = settings.disabledRepos.filter((r) => r.indexUrl !== u);
      repo = "";
    });
  }

  function toggleRepo(r) {
    repoAction(r.indexUrl, async () => {
      if (disabled(r.indexUrl)) {
        await api.addStore(filtered.current(r.indexUrl)); // saved when the filter may have had another port
        settings.disabledRepos = settings.disabledRepos.filter((d) => d.indexUrl !== r.indexUrl);
      } else {
        await api.removeStore(r.indexUrl);
        settings.disabledRepos = [...settings.disabledRepos, { indexUrl: r.indexUrl, name: r.name }];
      }
    });
  }

  function removeRepo(r) {
    if (!confirm(`Remove ${r.name || "this repository"}? Installed extensions from it keep working but stop getting updates.`)) return;
    repoAction(r.indexUrl, async () => {
      if (!disabled(r.indexUrl)) await api.removeStore(r.indexUrl);
      settings.disabledRepos = settings.disabledRepos.filter((d) => d.indexUrl !== r.indexUrl);
    });
  }

  async function act(ext, action) {
    if (action === "uninstall" && !confirm(`Uninstall ${ext.name}? Titles from it stay in your library.`)) return;
    busy[ext.pkgName] = true;
    try {
      await api.extension(ext.pkgName, action);
      await load();
    } catch (e) {
      error = e.message;
    } finally {
      busy[ext.pkgName] = false;
    }
  }

  async function updateAll() {
    updatingAll = true;
    for (const e of updates) {
      busy[e.pkgName] = true;
      try {
        await api.extension(e.pkgName, "update");
      } catch (err) {
        error = `${e.name}: ${err.message}`;
      }
      busy[e.pkgName] = false;
    }
    await load();
    updatingAll = false;
  }

  $effect(() => {
    try { localStorage.setItem("ext-lang", lang); } catch {}
  });

  let tab = $derived(settings.extTab);
  let repos = $derived([
    ...stores.filter((s) => !disabled(s.indexUrl)),
    ...settings.disabledRepos.filter((d) => !stores.some((s) => s.indexUrl === d.indexUrl)),
  ]);
  let installed = $derived((exts ?? []).filter((e) => e.isInstalled));
  let updates = $derived(installed.filter((e) => e.hasUpdate));
  let langs = $derived([...new Set((exts ?? []).map((e) => e.lang))].sort());

  let shown = $derived.by(() => {
    const f = filter.trim().toLowerCase();
    const match = (e) => e.name.toLowerCase().includes(f);
    if (tab === "installed") {
      return installed
        .filter(match)
        .sort((a, b) => b.hasUpdate - a.hasUpdate || b.isObsolete - a.isObsolete || a.name.localeCompare(b.name));
    }
    return (exts ?? [])
      .filter((e) => !e.isInstalled && (lang === "*" || e.lang === lang || e.lang === "all") && match(e))
      .sort((a, b) => a.name.localeCompare(b.name));
  });
</script>

<div class="scroll">
  <div class="page-head">
    <h1>Extensions</h1>
    <div class="tabs">
      <button class:on={tab === "available"} onclick={() => (settings.extTab = "available")}>Available</button>
      <button class:on={tab === "installed"} onclick={() => (settings.extTab = "installed")}>
        Installed
        {#if installed.length}<span class="n">{installed.length}</span>{/if}
        {#if updates.length}<span class="n up" title="{updates.length} update(s)">{updates.length}↑</span>{/if}
      </button>
      <button class:on={tab === "repos"} onclick={() => (settings.extTab = "repos")}>
        Repositories
        {#if repos.length}<span class="n">{repos.length}</span>{/if}
      </button>
    </div>
    <span class="grow"></span>
    {#if exts?.length && tab !== "repos"}
      <input placeholder="Search extensions" bind:value={filter} />
      {#if tab === "available"}
        <select bind:value={lang}>
          <option value="*">All languages</option>
          {#each langs as l}<option value={l}>{l}</option>{/each}
        </select>
      {:else if updates.length}
        <button class="primary" onclick={updateAll} disabled={updatingAll}>
          {updatingAll ? "Updating…" : `Update all (${updates.length})`}
        </button>
      {/if}
    {/if}
  </div>

  {#if error}<div class="error">{error}</div>{/if}
  {#if tab === "repos"}
    <form class="repo" onsubmit={addRepo}>
      <input placeholder="Repository index URL (index.pb or index.min.json)" bind:value={repo} />
      <label class="sfw" title="Hide extensions the repository rates NSFW (protobuf index.pb repos)">
        <input type="checkbox" class="switch" bind:checked={sfw} /> Hide NSFW
      </label>
      <button type="submit" disabled={!!repoBusy}>Add repository</button>
    </form>
    {#if !repos.length}
      <div class="notice">
        <b>Imu comes without manga sources.</b> Paste an extension repository's index URL above to see the
        extensions it offers, then install the ones you want. Imu doesn't host or provide any content. You're
        responsible for the repositories and extensions you add.
      </div>
    {:else}
      <div class="list">
        {#each repos as r (r.indexUrl)}
          {@const off = disabled(r.indexUrl)}
          <div class="ext" class:off>
            <div class="info">
              <div class="name">
                {(r.name || "Repository").replace(/ \(SFW\)$/, "")}
                {#if filtered.is(r.indexUrl)}<span class="tag new">SFW</span>{/if}
                {#if off}<span class="tag">disabled</span>{/if}
              </div>
              <div class="muted meta url">{upstream(r.indexUrl)}</div>
            </div>
            {#if repoBusy === r.indexUrl}
              <div class="spinner small"></div>
            {:else}
              <input
                type="checkbox"
                class="switch"
                checked={!off}
                disabled={!!repoBusy}
                title={off ? "Enable" : "Disable"}
                onchange={() => toggleRepo(r)}
              />
              <button class="ghost del" disabled={!!repoBusy} onclick={() => removeRepo(r)}>Remove</button>
            {/if}
          </div>
        {/each}
      </div>
      <div class="note muted">
        Turning a repository off hides its extensions. Ones you already installed keep working and show as
        obsolete until it is back on.
      </div>
    {/if}
  {:else if !exts}
    <div class="spinner"></div>
  {:else if !exts.length}
    <div class="empty">No extensions yet. Add a repository in <b>Repositories</b> to see what you can install.</div>
  {:else if !shown.length}
    <div class="empty">
      {#if filter}Nothing matches “{filter}”.
      {:else if tab === "installed"}Nothing installed yet. Find sources in <b>Available</b>.
      {:else}Everything in this language is already installed.{/if}
    </div>
  {:else}
    <div class="list">
      {#each shown as e (e.pkgName)}
        <div class="ext">
          <img src={url(e.iconUrl)} alt="" />
          <div class="info">
            <div class="name">
              {e.name}
              {#if e.isObsolete}<span class="tag bad">obsolete</span>{/if}
              {#if e.hasUpdate}<span class="tag new">update</span>{/if}
            </div>
            <div class="muted meta">{e.lang} · v{e.versionName}</div>
          </div>
          {#if busy[e.pkgName]}
            <div class="spinner small"></div>
          {:else if e.isInstalled}
            <div class="actions">
              {#if e.hasUpdate}<button class="primary" onclick={() => act(e, "update")}>Update</button>{/if}
              <button class="ghost" onclick={() => act(e, "uninstall")}>Uninstall</button>
            </div>
          {:else}
            <button onclick={() => act(e, "install")}>Install</button>
          {/if}
        </div>
      {/each}
    </div>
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
  .n.up { background: #2bb36a; color: #fff; }

  .repo { display: flex; gap: 8px; padding: 0 var(--gutter) 8px; }
  .repo input { flex: 1; }
  @media (max-width: 599px) { .repo { flex-wrap: wrap; } .repo input:not(.switch) { flex-basis: 100%; } .repo button { margin-left: auto; } }
  .sfw { display: flex; align-items: center; gap: 8px; color: var(--dim); white-space: nowrap; }
  .url { word-break: break-all; }
  .ext.off { opacity: 0.6; }
  .tag { color: var(--dim); background: var(--chip); }
  .del:hover { color: var(--danger); }
  .note { padding: 0 var(--gutter) 28px; font-size: 12px; }
  .list { display: flex; flex-direction: column; gap: 6px; padding: 8px var(--gutter) 28px; }
  .ext {
    display: flex; align-items: center; gap: 14px;
    padding: 10px 14px; background: var(--panel);
    border: 1px solid var(--line); border-radius: var(--radius);
  }
  img { width: 36px; height: 36px; border-radius: 8px; }
  .info { flex: 1; min-width: 0; }
  .name { font-weight: 500; display: flex; align-items: center; gap: 8px; }
  .meta { font-size: 12px; }
  .tag { font-size: 11px; font-weight: 600; padding: 1px 7px; border-radius: 10px; }
  .tag.bad { color: var(--danger); background: color-mix(in srgb, var(--danger) 14%, transparent); }
  .tag.new { color: #2bb36a; background: color-mix(in srgb, #2bb36a 14%, transparent); }
  .actions { display: flex; gap: 6px; }
  .actions .ghost:hover { color: var(--danger); }
  .spinner.small { width: 18px; height: 18px; margin: 0 22px; border-width: 2px; }
</style>
