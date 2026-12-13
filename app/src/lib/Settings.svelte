<script>
  import { api } from "./api.js";
  import { settings, resetSettings, ACCENTS, FOCUS, setFocus, hdrSupport } from "./settings.svelte.js";
  const hdr = hdrSupport();
  import Seg from "./Seg.svelte";
  import { LANGS } from "./subs.js";
  import { invoke } from "@tauri-apps/api/core";
  import { android } from "./platform.js";
  import { MODULE, SMOOTH, checkGpu, moduleInstalled, supported as gpuOk } from "./upscale.js";

  const sections = [
    ["appearance", "Appearance"],
    ["watching", "Watching"],
    ["library", "Library"],
    ["reader", "Reader"],
    ["video", "Video"],
    ...(android ? [] : [["modules", "Modules"]]), // upscaling + audio fix: desktop-only
    ...(android ? [] : [["downloads", "Downloads"]]), // Android downloads: phase 4 (docs/ANDROID.md)
    ["data", "Data & storage"],
    ["about", "About"],
  ];

  // Options that live on the Suwayomi server.
  let server = $state(null);
  let version = $state("");
  let error = $state("");
  let note = $state("");

  // No manga server on Android yet (phase 3): its options just stay hidden.
  if (!android) api.serverSettings().then(
    (d) => ((server = d.settings), (version = d.aboutServer.version)),
    (e) => (error = e.message),
  );

  async function setServer(key, value) {
    const old = server[key];
    server[key] = value;
    try {
      await api.setServerSettings({ [key]: value });
    } catch (e) {
      server[key] = old;
      error = e.message;
    }
  }

  async function run(fn, done) {
    try {
      await fn();
      note = done;
      setTimeout(() => (note = ""), 2500);
    } catch (e) {
      error = e.message;
    }
  }

  // Optional modules, downloaded on demand (src-tauri/src/modules.rs checks every file).
  const native = !!window.__TAURI_INTERNALS__;
  const MODS = [
    {
      id: "ffmpeg",
      name: "Audio fix (ffmpeg)",
      about:
        "Gives sound to movies and shows whose audio Imu can't play on its own (Dolby Digital, Dolby Atmos, DTS, TrueHD). The picture is untouched; only the audio is converted, as it plays. Also shows subtitles that come inside the video file (common in MKV releases).",
      fine: "ffmpeg 9.1 by the FFmpeg project (Gyan's Windows build), GPL-3.0, downloaded from its official release and run as a separate program. 120 MB download, 110 MB on disk.",
      cpu: true,
    },
    {
      id: SMOOTH,
      name: "AI upscaling · Smooth (Real-ESRGAN AnimeVideo v3)",
      about:
        "Upscales old, low-resolution anime 4× while it plays: smooths blocky pixels, jagged lines and compression noise. Best for 480p–576p shows.",
      fine: "Model by xinntao (Real-ESRGAN), BSD-3-Clause. 2.5 MB download.",
    },
    {
      id: MODULE,
      name: "AI upscaling · Sharp & HD (AnimeJaNai V3)",
      about: "Upscales anime 2× while it plays: cleaner, crisper lines with detail kept. Best for 720p–1080p shows.",
      fine: "Models by the-database, CC BY-NC-SA 4.0 (personal, non-commercial use). 24 MB download, 10 MB on disk.",
    },
  ];
  let mods = $state({}); // id → checking | installed | missing | installing
  for (const m of MODS) {
    mods[m.id] = "checking";
    (native || !m.cpu ? moduleInstalled(m.id) : Promise.resolve(false)).then((ok) => (mods[m.id] = ok ? "installed" : "missing"));
  }

  let gpu = $state(null);
  checkGpu().then((r) => (gpu = r));
  const LEVEL = { good: "Ready", limited: "Limited", slow: "May not work", none: "Not supported" };

  async function install(m) {
    if (!m.cpu && gpu?.level === "slow" && !confirm(`${gpu.gpu}: ${gpu.note}

Install anyway?`)) return;
    mods[m.id] = "installing";
    try {
      await invoke("module_install", { id: m.id });
      mods[m.id] = "installed";
      note = m.cpu ? "Audio fix installed. It works by itself from the next video you open." : "Upscaling module installed. Turn it on from the player's ✦ menu.";
      setTimeout(() => (note = ""), 3000);
    } catch (e) {
      mods[m.id] = "missing";
      error = `Couldn't install ${m.name}: ${e}`;
    }
  }

  async function remove(m) {
    if (!confirm("Remove this upscaling module? You can install it again any time.")) return;
    await run(() => invoke("module_uninstall", { id: m.id }), "Upscaling module removed.");
    mods[m.id] = "missing";
    if (Object.values(mods).every((v) => v !== "installed")) settings.upscale = false;
  }

  let el;
  const jump = (id) => el.querySelector("#" + id)?.scrollIntoView({ behavior: "smooth" });
</script>

<div class="wrap">
  <nav class="toc">
    <h1>Settings</h1>
    {#each sections as [id, label]}<button class="ghost" onclick={() => jump(id)}>{label}</button>{/each}
  </nav>

  <div class="scroll" bind:this={el}>
    <div class="content">
      {#if error}<div class="error">{error}</div>{/if}

      <section id="appearance">
        <h2>Appearance</h2>
        <div class="card">
          <div class="row">
            <div><b>Theme</b><span>System follows your {android ? "phone's" : "Windows"} setting.</span></div>
            <Seg bind:value={settings.theme} options={[["system", "System"], ["dark", "Dark"], ["light", "Light"], ["amoled", "Pure black"]]} />
          </div>
          <div class="row">
            <div><b>Accent colour</b><span>Buttons, highlights and progress.</span></div>
            <div class="swatches">
              {#each ACCENTS as c}
                <button
                  class="swatch"
                  class:on={settings.accent === c}
                  style="background:{c}"
                  aria-label="Accent {c}"
                  onclick={() => (settings.accent = c)}
                ></button>
              {/each}
              <input type="color" bind:value={settings.accent} title="Custom colour" />
            </div>
          </div>
          <div class="row">
            <div><b>Cover size</b><span>How large covers are in Library and Browse.</span></div>
            <Seg bind:value={settings.coverSize} options={[["small", "Small"], ["medium", "Medium"], ["large", "Large"]]} />
          </div>
          <label class="row">
            <div><b>Unread badges</b><span>Show the number of unread chapters on covers.</span></div>
            <input type="checkbox" class="switch" bind:checked={settings.unreadBadges} />
          </label>
        </div>
      </section>

      <section id="watching">
        <h2>Watching</h2>
        <div class="card">
          <div class="row">
            <div><b>Main focus</b><span>What Home shows first. TV & Movies opens on its popular list.</span></div>
            <Seg value={settings.focus} onchange={(f) => (setFocus(f), f === "anime" && (settings.showAnime = true))} options={FOCUS.map(([id, label]) => [id, label])} />
          </div>
          <label class="row">
            <div><b>Show anime</b><span>Off hides the Anime tab and the anime list on Home.</span></div>
            <input type="checkbox" class="switch" bind:checked={settings.showAnime} disabled={settings.focus === "anime"} />
          </label>
        </div>
      </section>

      <section id="library">
        <h2>Library</h2>
        <div class="card">
          <label class="row">
            <div><b>Check for new chapters on launch</b><span>Runs a library update every time Imu opens.</span></div>
            <input type="checkbox" class="switch" bind:checked={settings.updateOnStart} />
          </label>
          {#if server}
            <div class="row">
              <div><b>Automatic updates</b><span>Checks your library in the background while Imu is open.</span></div>
              <select value={server.globalUpdateInterval} onchange={(e) => setServer("globalUpdateInterval", +e.currentTarget.value)}>
                <option value={0}>Off</option>
                <option value={6}>Every 6 hours</option>
                <option value={12}>Every 12 hours</option>
                <option value={24}>Daily</option>
                <option value={48}>Every 2 days</option>
                <option value={168}>Weekly</option>
              </select>
            </div>
            <label class="row">
              <div><b>Skip titles with unread chapters</b></div>
              <input type="checkbox" class="switch" checked={server.excludeUnreadChapters} onchange={(e) => setServer("excludeUnreadChapters", e.currentTarget.checked)} />
            </label>
            <label class="row">
              <div><b>Skip titles you haven't started</b></div>
              <input type="checkbox" class="switch" checked={server.excludeNotStarted} onchange={(e) => setServer("excludeNotStarted", e.currentTarget.checked)} />
            </label>
            <label class="row">
              <div><b>Skip completed titles</b></div>
              <input type="checkbox" class="switch" checked={server.excludeCompleted} onchange={(e) => setServer("excludeCompleted", e.currentTarget.checked)} />
            </label>
            <label class="row">
              <div><b>Refresh covers and details</b><span>Also updates metadata during library updates. Slower.</span></div>
              <input type="checkbox" class="switch" checked={server.updateMangas} onchange={(e) => setServer("updateMangas", e.currentTarget.checked)} />
            </label>
          {/if}
        </div>
      </section>

      <section id="reader">
        <h2>Reader</h2>
        <div class="card">
          <div class="row">
            <div><b>Default reading mode</b><span>Long strip suits webtoons and manhwa.</span></div>
            <Seg bind:value={settings.readerMode} options={[["curl", "Page curl"], ["webtoon", "Long strip"]]} />
          </div>
          <div class="row">
            <div><b>Reading direction</b><span>For page curl. Manga reads right to left.</span></div>
            <Seg bind:value={settings.rtl} options={[[true, "Right to left"], [false, "Left to right"]]} />
          </div>
          <div class="row">
            <div><b>Page turn speed</b><span>For {android ? "taps" : "clicks, keys and the mouse wheel"}.</span></div>
            <Seg bind:value={settings.turnSpeed} options={[["instant", "Instant"], ["fast", "Fast"], ["normal", "Normal"], ["slow", "Slow"]]} />
          </div>
          <div class="row">
            <div><b>Background</b></div>
            <Seg bind:value={settings.readerBg} options={[["black", "Black"], ["dark", "Dark gray"], ["white", "White"]]} />
          </div>
          <label class="row">
            <div><b>Show page number</b></div>
            <input type="checkbox" class="switch" bind:checked={settings.pageNumber} />
          </label>
          <div class="row">
            <div><b>Long strip width</b><span>{settings.stripWidth}px{android ? " · or pinch the strip" : ""}</span></div>
            <input type="range" min="160" max="1600" step="20" bind:value={settings.stripWidth} />
          </div>
        </div>
      </section>

      <section id="video">
        <h2>Video</h2>
        <div class="card">
          <label class="row">
            <div><b>Skip intro button</b><span>Shows for the first 10 seconds of an episode and jumps ahead 80 seconds.</span></div>
            <input type="checkbox" class="switch" bind:checked={settings.skipIntro} />
          </label>
          <div class="row">
            <div><b>Subtitles</b><span>Turned on automatically when an addon has this language.</span></div>
            <select bind:value={settings.subLang}>
              <option value="">Off</option>
              {#each LANGS as [code, name]}<option value={code}>{name}</option>{/each}
            </select>
          </div>
          <div class="row">
            <div><b>Audio language</b><span>For releases with more than one audio track (dub and original).</span></div>
            <select bind:value={settings.audioLang}>
              <option value="">File's default</option>
              {#each LANGS as [code, name]}<option value={code}>{name}{code === "jpn" ? " (original)" : ""}</option>{/each}
            </select>
          </div>
          <div class="row">
            <div><b>Subtitle size</b></div>
            <Seg bind:value={settings.subSize} options={[["small", "Small"], ["medium", "Medium"], ["large", "Large"]]} />
          </div>
          <label class="row">
            <div>
              <b>Prefer HDR streams</b>
              <span>
                Screen: {hdr.screen ? "HDR on" : android ? "HDR off" : "HDR off (turn on \"Use HDR\" in Windows display settings)"} ·
                HEVC: {hdr.hevc ? "supported" : "not supported (install HEVC Video Extensions)"}.
                {hdr.screen && hdr.hevc ? "HDR streams are picked first." : "Until both are on, SDR streams are picked first."}
              </span>
            </div>
            <input type="checkbox" class="switch" bind:checked={settings.preferHdr} />
          </label>
        </div>
      </section>

      {#if !android}
      <section id="modules">
        <h2>Modules</h2>
        <div class="card">
          {#each MODS as m (m.id)}
            <div class="row">
              <div>
                <b>{m.name}</b>
                <span>{m.about}</span>
                <span class="fine">{m.fine} Every file is checked against a pinned checksum.</span>
              </div>
              {#if !m.cpu && (!gpuOk() || gpu?.level === "none")}<span class="muted">Not supported here</span>
              {:else if mods[m.id] === "installed"}
                <div class="mod-actions">
                  <span class="ok">Installed</span>
                  {#if native}<button onclick={() => remove(m)}>Remove</button>{/if}
                </div>
              {:else if mods[m.id] === "installing"}<button disabled>Installing…</button>
              {:else if mods[m.id] === "missing"}
                {#if native}<button class="primary" onclick={() => install(m)}>Install</button>
                {:else}<span class="muted">Desktop app only</span>{/if}
              {/if}
            </div>
          {/each}
          <div class="row">
            <div>
              <b>Your GPU</b>
              <span>
                {gpu ? gpu.gpu : "Checking…"}{gpu?.ms
                  ? ` · 480p frame: ${gpu.ms.fast.toFixed(1)} ms light model, ${gpu.ms.best.toFixed(1)} ms heaviest`
                  : ""}
              </span>
              {#if gpu}<span class="gpu-note {gpu.level}">{gpu.note}</span>{/if}
            </div>
            {#if gpu}<span class="level {gpu.level}">{LEVEL[gpu.level]}</span>{/if}
          </div>
        </div>
      </section>
      {/if}

      {#if !android}
      <section id="downloads">
        <h2>Downloads</h2>
        <div class="card">
          {#if server}
            <label class="row">
              <div><b>Download new chapters automatically</b><span>For titles in your library, after each update.</span></div>
              <input type="checkbox" class="switch" checked={server.autoDownloadNewChapters} onchange={(e) => setServer("autoDownloadNewChapters", e.currentTarget.checked)} />
            </label>
            <label class="row">
              <div><b>Save as CBZ</b><span>One archive per chapter instead of a folder of images.</span></div>
              <input type="checkbox" class="switch" checked={server.downloadAsCbz} onchange={(e) => setServer("downloadAsCbz", e.currentTarget.checked)} />
            </label>
          {:else}<div class="row muted">Loading…</div>{/if}
        </div>
      </section>
      {/if}

      <section id="data">
        <h2>Data & storage</h2>
        <div class="card">
          {#if server}
            <div class="row">
              <div><b>Automatic backups</b><span>Library, progress and settings.</span></div>
              <select value={server.backupInterval} onchange={(e) => setServer("backupInterval", +e.currentTarget.value)}>
                <option value={0}>Off</option>
                <option value={1}>Daily</option>
                <option value={3}>Every 3 days</option>
                <option value={7}>Weekly</option>
              </select>
            </div>
          {/if}
          <div class="row">
            <div><b>Clear image cache</b><span>Frees space used by cached pages and covers.</span></div>
            <button onclick={() => run(api.clearImageCache, "Image cache cleared.")}>Clear</button>
          </div>
          <div class="row">
            <div><b>Clear cookies</b><span>Try this if a source keeps failing to load.</span></div>
            <button onclick={() => run(api.clearCookies, "Cookies cleared.")}>Clear</button>
          </div>
          <div class="row">
            <div><b>Reset app settings</b><span>Restores appearance and reader options to their defaults.</span></div>
            <button onclick={() => run(resetSettings, "Settings reset.")}>Reset</button>
          </div>
        </div>
      </section>

      <section id="about">
        <h2>About</h2>
        <div class="card">
          <div class="row"><div><b>Imu</b><span>Version 0.1.0</span></div></div>
          {#if !android}<div class="row"><div><b>Suwayomi server</b><span>{version || "…"}</span></div></div>{/if}
          <div class="row">
            <div><span>Page curl and two-page spreads from Foldchiyomi. Sources run on {android ? "Mihon extensions, with Mihon's source API (Apache-2.0)" : "Suwayomi-Server"}.</span></div>
          </div>
        </div>
      </section>
    </div>
  </div>

  {#if note}<div class="toast">{note}</div>{/if}
</div>

<style>
  .wrap { display: flex; height: 100%; }
  .toc { width: 200px; flex: none; padding: 22px 12px; display: flex; flex-direction: column; gap: 2px; }
  .toc h1 { padding: 0 12px 14px; }
  .toc button { text-align: left; color: var(--dim); }
  .toc button:hover { color: var(--text); }
  /* Phone width: the title on top, no section menu, and a control that doesn't fit beside its
     label goes under it (switches still fit beside). */
  .wrap > .scroll { flex: 1; }
  .content { max-width: 820px; padding: 22px var(--gutter) 80px; }
  section { margin-bottom: 30px; scroll-margin-top: 20px; }
  section h2 { margin: 0 0 10px 4px; color: var(--dim); font-size: 13px; text-transform: uppercase; letter-spacing: 0.06em; }
  .card { background: var(--panel); border: 1px solid var(--line); border-radius: 12px; overflow: hidden; }
  .row {
    display: flex; align-items: center; justify-content: space-between; gap: 20px;
    padding: 14px 18px; min-height: 58px;
  }
  .row + .row { border-top: 1px solid var(--line); }
  label.row { cursor: pointer; }
  .row > div:first-child { display: flex; flex-direction: column; min-width: 0; }
  .row b { font-weight: 500; }
  .row span { font-size: 12.5px; color: var(--dim); }
  .swatches { display: flex; align-items: center; gap: 8px; flex: none; }
  .swatch { width: 24px; height: 24px; padding: 0; border-radius: 50%; border: 2px solid transparent; }
  .swatch.on { box-shadow: 0 0 0 2px var(--panel), 0 0 0 4px var(--text); }
  input[type="color"] { width: 28px; height: 28px; padding: 0; border: 0; background: none; cursor: pointer; }
  input[type="range"] { width: 220px; accent-color: var(--accent); padding: 0; border: 0; background: none; }
  select { min-width: 160px; }
  .row span.fine { font-size: 11.5px; opacity: 0.8; margin-top: 4px; }
  .mod-actions { display: flex; align-items: center; gap: 12px; flex: none; }
  .row .ok { color: var(--accent); font-size: 13px; }
  .row .muted { font-size: 13px; flex: none; }
  .row span.gpu-note { font-size: 12.5px; margin-top: 4px; }
  .row span.gpu-note.limited, .level.limited { color: #e6b450; }
  .row span.gpu-note.slow, .row span.gpu-note.none, .level.slow, .level.none { color: #ff8a80; }
  .level { flex: none; font-size: 12px; font-weight: 600; padding: 3px 10px; border-radius: 20px; background: var(--raised); }
  .row .level.good { color: var(--accent); }
  .toast {
    position: fixed; left: 50%; bottom: 30px; transform: translateX(-50%);
    background: var(--raised); border: 1px solid var(--line); padding: 8px 18px; border-radius: 20px;
  }
  @media (max-width: 999px) {
    .wrap { flex-direction: column; }
    .toc { width: auto; padding: 18px 16px 0; }
    .toc h1 { padding: 0; }
    .toc button { display: none; }
    .content { padding: 14px var(--gutter) 60px; }
    .row { flex-wrap: wrap; gap: 12px; }
    .row > div:first-child { flex: 1 1 220px; }
    .swatches { flex-wrap: wrap; }
  }
</style>
