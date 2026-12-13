<script>
  import "../app.css";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { api } from "$lib/api.js";
  import { nav, go, back, prevTab } from "$lib/nav.svelte.js";
  import Home from "$lib/Home.svelte";
  import Setup from "$lib/Setup.svelte";
  import Library from "$lib/Library.svelte";
  import Browse from "$lib/Browse.svelte";
  import Source from "$lib/Source.svelte";
  import Extensions from "$lib/Extensions.svelte";
  import Manga from "$lib/Manga.svelte";
  import Reader from "$lib/Reader.svelte";
  import Settings from "$lib/Settings.svelte";
  import Anime from "$lib/Anime.svelte";
  import Show from "$lib/Show.svelte";
  import Player from "$lib/Player.svelte";
  import { settings } from "$lib/settings.svelte.js";
  import { android } from "$lib/platform.js";
  import { checkUpdate } from "$lib/update.js";

  // Null outside the native window (e.g. the UI opened in a plain browser for testing).
  const win = window.__TAURI_INTERNALS__ ? getCurrentWindow() : null;
  let ready = $state(false);
  let slow = $state(false);

  // The server takes a few seconds to boot (longer on first run); wait for it.
  (async () => {
    const started = Date.now();
    while (true) {
      try {
        await api.ping();
        ready = true;
        api.fixStores().catch(() => {});
        if (settings.updateOnStart) api.updateLibrary().catch(() => {});
        return;
      } catch {
        if (Date.now() - started > 45000) slow = true;
        await new Promise((r) => setTimeout(r, 700));
      }
    }
  })();

  const allTabs = [
    { id: "home", label: "Home", icon: "M3 11l9-7 9 7M5 9.5V20h5v-6h4v6h5V9.5" },
    { id: "library", label: "Library", icon: "M4 4h6v16H4zM14 4h6v16h-6z" },
    { id: "browse", label: "Browse", icon: "M11 4a7 7 0 1 0 0 14 7 7 0 0 0 0-14zM20 20l-4-4" },
    { id: "anime", label: "Anime", icon: "M3 6h18v12H3zM10 9.5l4.5 2.5-4.5 2.5z" },
    { id: "tv", label: "TV & Movies", icon: "M3 7h18v12H3zM8 3l4 4 4-4" },
    { id: "extensions", label: "Extensions", icon: "M9 3h6v4h4v6h-4v4h-6v-4H5V7h4z" },
  ];
  // Anime can be turned off (setup or Settings): its tab goes, and an open Anime tab falls back to Home.
  let tabs = $derived(allTabs.filter((t) => t.id !== "anime" || settings.showAnime));
  $effect(() => {
    if (!settings.showAnime && nav.tab === "anime") go("home");
  });
  const settingsTab = {
    id: "settings",
    label: "Settings",
    icon: "M12 9a3 3 0 1 0 0 6 3 3 0 0 0 0-6zM19.4 15a1.7 1.7 0 0 0 .3 1.8l.1.1a2 2 0 1 1-2.8 2.8l-.1-.1a1.7 1.7 0 0 0-1.8-.3 1.7 1.7 0 0 0-1 1.5V21a2 2 0 1 1-4 0v-.1a1.7 1.7 0 0 0-1.1-1.5 1.7 1.7 0 0 0-1.8.3l-.1.1a2 2 0 1 1-2.8-2.8l.1-.1a1.7 1.7 0 0 0 .3-1.8 1.7 1.7 0 0 0-1.5-1H3a2 2 0 1 1 0-4h.1a1.7 1.7 0 0 0 1.5-1.1 1.7 1.7 0 0 0-.3-1.8l-.1-.1a2 2 0 1 1 2.8-2.8l.1.1a1.7 1.7 0 0 0 1.8.3H9a1.7 1.7 0 0 0 1-1.5V3a2 2 0 1 1 4 0v.1a1.7 1.7 0 0 0 1 1.5 1.7 1.7 0 0 0 1.8-.3l.1-.1a2 2 0 1 1 2.8 2.8l-.1.1a1.7 1.7 0 0 0-.3 1.8V9a1.7 1.7 0 0 0 1.5 1H21a2 2 0 1 1 0 4h-.1a1.7 1.7 0 0 0-1.5 1z",
  };

  let peek = $state(false);
  let sidebar = $state();
  // The sidebar can slide in under a pointer that is already moving away, so "mouseleave" never
  // fires: any movement over the page to its right puts it away too.
  const unpeek = (e) => peek && e.clientX > sidebar.getBoundingClientRect().right + 4 && (peek = false);
  $effect(() => {
    if (!nav.immersive) peek = false;
  });
  let folded = $derived(settings.sidebarCollapsed || nav.immersive);
  // In the player the sidebar is hidden; the toggle brings it back as you normally have it.
  function toggleSidebar() {
    if (nav.immersive) nav.immersive = false;
    else settings.sidebarCollapsed = !settings.sidebarCollapsed;
  }

  function onKey(e) {
    if (e.ctrlKey && e.key.toLowerCase() === "b") {
      toggleSidebar();
      return e.preventDefault();
    }
    // In fullscreen, Escape only leaves fullscreen.
    if (e.key === "Escape" && nav.stack.length && !document.fullscreenElement && document.activeElement?.tagName !== "INPUT") back();
  }
  // Android: a newer APK on GitHub? Offer it once per launch.
  let update = $state(null);
  if (android) checkUpdate().then((u) => (update = u));

  // Android back button (MainActivity): close the top page, else the tab before; false lets it leave.
  if (android)
    window.imuBack = () => {
      if (nav.stack.length) return back(), true;
      return prevTab();
    };
  // Mouse "back" side button.
  // No browser right-click menu (Back, Refresh, Print…): Imu isn't a web page. Text fields keep it
  // for cut/copy/paste; in dev, Shift+right-click still opens it for Inspect.
  function onMenu(e) {
    if (e.target.closest?.("input, textarea, [contenteditable]") || (import.meta.env.DEV && e.shiftKey)) return;
    e.preventDefault();
  }
  function onMouse(e) {
    if (e.button === 3 && nav.stack.length) back();
  }
</script>

<svelte:window onkeydown={onKey} onmouseup={onMouse} oncontextmenu={onMenu} />

<div class="app" class:android>
  {#if update}
    <div class="update" role="status">
      <span>Imu {update.version} is available.</span>
      <button class="primary" onclick={() => (window.ImuManga.openUrl(update.url), (update = null))}>Download</button>
      <button class="ghost" onclick={() => (update = null)} aria-label="Dismiss">✕</button>
    </div>
  {/if}
  {#if !android}
  <header class="titlebar" data-tauri-drag-region>
    {#if ready}
      <button
        class="side-toggle"
        onclick={toggleSidebar}
        title="{folded ? 'Expand' : 'Collapse'} sidebar (Ctrl+B)"
        aria-label="{folded ? 'Expand' : 'Collapse'} sidebar"
        aria-expanded={!folded}
      >
        <svg viewBox="0 0 24 24"><path d="M4 5h16v14H4zM9.5 5v14" /><path class="chev" class:flip={folded} d="M15.5 10l-2 2 2 2" /></svg>
      </button>
    {/if}
    <span class="brand" data-tauri-drag-region><img src="/icon.png" alt="" data-tauri-drag-region />Imu</span>
    <div class="controls">
      <button aria-label="Minimize" onclick={() => win?.minimize()}>
        <svg viewBox="0 0 10 10"><path d="M1 5h8" /></svg>
      </button>
      <button aria-label="Maximize" onclick={() => win?.toggleMaximize()}>
        <svg viewBox="0 0 10 10"><rect x="1.5" y="1.5" width="7" height="7" /></svg>
      </button>
      <button aria-label="Close" class="close" onclick={() => win?.close()}>
        <svg viewBox="0 0 10 10"><path d="M1.5 1.5l7 7M8.5 1.5l-7 7" /></svg>
      </button>
    </div>
  </header>
  {/if}

  {#if ready && !settings.setupDone}<Setup />{/if}
  {#if !ready}
    <div class="boot">
      <div class="spinner"></div>
      <p>Starting the library server…</p>
      {#if slow}
        <p class="muted small">
          This is taking a while. The first launch sets up the server, which can take a minute.
          If it never finishes, restart Imu.
        </p>
      {/if}
    </div>
  {:else}
    <div class="body">
      <!-- In the player the sidebar is hidden; the left edge (middle) slides it in over the video. -->
      {#if nav.immersive && !peek}
        <div class="peek-zone" onmouseenter={() => (peek = true)} role="presentation"></div>
      {/if}
      <nav
        bind:this={sidebar}
        class="sidebar"
        class:collapsed={settings.sidebarCollapsed}
        class:hidden={nav.immersive}
        class:peek={nav.immersive && peek}
        onmouseleave={() => (peek = false)}
      >
        {#snippet tab(t)}
          <button
            class="tab"
            class:active={nav.tab === t.id && !nav.stack.length}
            onclick={() => go(t.id)}
            title={settings.sidebarCollapsed || nav.immersive ? t.label : null}
            aria-label={t.label}
          >
            <svg viewBox="0 0 24 24"><path d={t.icon} /></svg>
            <span class="label">{t.label}</span>
          </button>
        {/snippet}
        {#each tabs as t}{@render tab(t)}{/each}
        <span class="grow"></span>
        {@render tab(settingsTab)}
      </nav>

      <main onmousemove={unpeek}>
        <div class="layer">
          {#if nav.tab === "home"}{#key `${settings.focus}${settings.showAnime}`}<Home />{/key}
          {:else if nav.tab === "library"}<Library />
          {:else if nav.tab === "browse"}<Browse />
          {:else if nav.tab === "settings"}<Settings />
          {:else if nav.tab === "anime"}<Anime />
          {:else if nav.tab === "tv"}<Anime section="tv" />
          {:else}<Extensions />{/if}
        </div>
        <!-- Pushed pages stack over the tab, so going back keeps its scroll and results. -->
        {#each nav.stack as page, i (page)}
          <div class="layer">
            {#if page.type === "source"}<Source source={page.source} />
            {:else if page.type === "manga"}<Manga id={page.id} active={i === nav.stack.length - 1} />
            {:else if page.type === "reader"}<Reader manga={page.manga} chapters={page.chapters} chapterId={page.chapterId} />
            {:else if page.type === "show"}<Show itemType={page.itemType} id={page.id} active={i === nav.stack.length - 1} />
            {:else if page.type === "player"}<Player itemType={page.itemType} show={page.show} videos={page.videos} videoId={page.videoId} />{/if}
          </div>
        {/each}
      </main>
    </div>
  {/if}
</div>

<style>
  .update {
    position: fixed; z-index: 50; left: 50%; transform: translateX(-50%);
    bottom: calc(16px + env(safe-area-inset-bottom));
    display: flex; align-items: center; gap: 10px; padding: 8px 8px 8px 16px;
    background: var(--panel); border: 1px solid var(--line); border-radius: var(--radius);
    box-shadow: 0 8px 30px rgb(0 0 0 / 0.4); white-space: nowrap;
  }
  .app { display: flex; flex-direction: column; height: 100vh; }
  /* No title bar on Android: keep clear of the status bar, cutout and gesture bar. */
  .app.android {
    height: 100dvh;
    padding: env(safe-area-inset-top) env(safe-area-inset-right) env(safe-area-inset-bottom) env(safe-area-inset-left);
  }

  .titlebar {
    height: 36px;
    flex: none;
    display: flex;
    align-items: center;
    background: var(--panel);
    border-bottom: 1px solid var(--line);
  }
  .brand { padding-left: 6px; font-weight: 700; letter-spacing: 0.04em; color: var(--dim); flex: 1; display: flex; align-items: center; gap: 8px; }
  .brand img { width: 18px; height: 18px; }
  .controls { display: flex; height: 100%; }
  .controls button {
    width: 46px; height: 100%;
    border: 0; border-radius: 0; background: none; padding: 0;
    display: grid; place-items: center;
  }
  .controls button:hover { background: var(--hover); }
  .controls .close:hover { background: #c42b1c; }
  .controls svg { width: 10px; height: 10px; fill: none; stroke: var(--text); stroke-width: 1; }

  .boot { flex: 1; display: grid; place-content: center; text-align: center; color: var(--text); }
  .small { max-width: 380px; font-size: 13px; }

  .body { flex: 1; display: flex; min-height: 0; position: relative; }
  .sidebar {
    width: 200px;
    flex: none;
    overflow: hidden;
    transition: width 0.2s ease, padding 0.2s ease, border-width 0.2s ease;
    padding: 14px 10px;
    display: flex;
    flex-direction: column;
    gap: 2px;
    background: var(--panel);
    border-right: 1px solid var(--line);
  }
  .tab {
    display: flex; align-items: center; gap: 12px;
    border: 0; background: none; text-align: left;
    padding: 9px 12px; color: var(--dim); font-weight: 500;
  }
  .tab:hover { background: var(--hover); color: var(--text); }
  .tab.active { background: var(--accent-soft); color: var(--text); }
  .tab svg { width: 18px; height: 18px; fill: none; stroke: currentColor; stroke-width: 1.8; stroke-linejoin: round; stroke-linecap: round; }
  .tab.active svg { stroke: var(--accent); }
  .sidebar .grow { flex: 1; }
  .tab .label { white-space: nowrap; transition: opacity 0.15s; }
  .tab svg { flex: none; }
  .sidebar.collapsed { width: 60px; }
  .sidebar.collapsed .label { opacity: 0; }
  @media (min-width: 600px) and (max-width: 1099px) {
    .app.android .sidebar { width: 64px; padding: 14px 8px; gap: 6px; }
    /* Icon-only rail: square, centred buttons (the touch padding made tall pills). */
    .app.android .sidebar .tab { width: 48px; height: 48px; padding: 0; justify-content: center; }
    .app.android .sidebar .label { display: none; }
  }
  /* Player open: out of the layout, parked off-screen; peeking slides it in as a frosted strip. */
  .sidebar.hidden {
    position: absolute; left: 0; top: 0; bottom: 0; z-index: 20;
    width: 60px; transform: translateX(-100%); opacity: 0; pointer-events: none;
    transition: transform 0.22s ease, opacity 0.22s ease;
  }
  .sidebar.hidden .label { opacity: 0; }
  .sidebar.peek {
    transform: none; opacity: 1; pointer-events: auto;
    background: rgba(18, 18, 22, 0.55); /* dark glass in every theme: it sits on video */
    backdrop-filter: blur(18px) saturate(1.4);
    -webkit-backdrop-filter: blur(18px) saturate(1.4);
    border-right: 1px solid rgba(255, 255, 255, 0.1);
    box-shadow: 8px 0 30px rgba(0, 0, 0, 0.35);
  }
  .sidebar.peek .tab { color: rgba(255, 255, 255, 0.75); }
  .sidebar.peek .tab:hover { color: #fff; background: rgba(255, 255, 255, 0.12); }
  .peek-zone { position: absolute; left: 0; top: 25%; height: 50%; width: 14px; z-index: 21; }

  .side-toggle {
    width: 36px; height: 100%; margin-left: 4px; padding: 0;
    display: grid; place-items: center;
    border: 0; border-radius: 0; background: none; color: var(--dim);
  }
  .side-toggle:hover { background: var(--hover); color: var(--text); }
  .side-toggle svg { width: 18px; height: 18px; fill: none; stroke: currentColor; stroke-width: 1.8; stroke-linejoin: round; stroke-linecap: round; }
  .side-toggle .chev { transition: transform 0.2s ease; transform-origin: 14.5px 12px; }
  .side-toggle .chev.flip { transform: scaleX(-1); }

  main { flex: 1; position: relative; min-width: 0; }

  /* Fingers need bigger targets than a mouse. */
  @media (pointer: coarse) {
    .tab { padding: 12px; }
  }
  /* Phone-width (a foldable's cover screen; desktop windows never get this narrow): the sidebar
     becomes a bottom tab bar, icons only. Unfolded (600dp and up) keeps the sidebar. */
  @media (max-width: 599px) {
    .body { flex-direction: column-reverse; }
    .sidebar, .sidebar.collapsed {
      width: auto; flex-direction: row; padding: 4px;
      border-right: 0; border-top: 1px solid var(--line);
    }
    .sidebar .grow, .sidebar .label { display: none; }
    .tab { flex: 1; justify-content: center; }
  }
  .layer { position: absolute; inset: 0; background: var(--bg); }
</style>
