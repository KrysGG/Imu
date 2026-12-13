<script>
  import { onDestroy, tick } from "svelte";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { api } from "./api.js";
  import { back } from "./nav.svelte.js";
  import { createCurlRenderer } from "./curl.js";
  import { settings, TURN_MS, READER_BG } from "./settings.svelte.js";
  import { android } from "./platform.js";

  /** chapters: in reading order (oldest first). */
  let { manga, chapters, chapterId } = $props();

  // The toolbar toggles write these settings, so the reader opens the way it was last used.
  let mode = $derived(settings.readerMode); // "curl" | "webtoon"
  let rtl = $derived(settings.rtl);
  let bg = $derived(READER_BG[settings.readerBg] ?? READER_BG.dark);
  const rgb = (hex) => [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255);
  let chId = $state(chapterId);
  let pages = $state([]);
  let idx = $state(0);
  let loading = $state(true);
  let error = $state("");
  let ui = $state(true);
  let toast = $state("");
  let curReady = $state(false);
  let full = $state(false);

  // ---- two-page spreads (Android) ----
  // As in Foldchiyomi (github.com/GarrettKK/Foldchiyomi, Apache-2.0): two pages when the reader is
  // at least 600dp wide (a foldable unfolded), one on anything narrower (its cover screen), decided
  // live so folding mid-chapter just re-lays out. A wide page (already a spread) stands alone.
  // Each spread is drawn into one image; between two spreads the outer page turns over at the
  // spine like a book (curl.js). A lone wide page turns as one sheet.
  let readerW = $state(0);
  let spread = $derived(android && mode === "curl" && readerW >= 600);
  const wide = {}; // page url -> wider than tall, once its bitmap loads
  const alone = (i) => !!wide[pages[i]];
  /** Pages in the view starting at i: two when both are loaded, upright and spread mode is on. */
  const span = (i) => (spread && i + 1 < pages.length && pages[i + 1] in wide && !alone(i) && !alone(i + 1) ? 2 : 1);
  const after = (i) => i + span(i);
  const before = (i) => (spread && i >= 2 && pages[i - 2] in wide && !alone(i - 1) && !alone(i - 2) ? i - 2 : i - 1);

  let chIndex = $derived(chapters.findIndex((c) => c.id === chId));
  let chapter = $derived(chapters[chIndex]);

  // Null outside the native window (e.g. the UI opened in a plain browser for testing).
  const win = window.__TAURI_INTERNALS__ ? getCurrentWindow() : null;

  // ---- page images: fetched once into bitmaps, uploaded as textures near the current page ----
  let gen = 0; // bumps on chapter change so late loads from the old chapter are dropped
  let renderer = null;
  let canvas;
  const bitmaps = new Map(); // url -> Promise<ImageBitmap>
  const textures = new Map(); // page index -> { tex, rect }

  function bitmap(i) {
    const u = pages[i];
    if (!u) return null;
    if (!bitmaps.has(u)) {
      bitmaps.set(
        u,
        fetch(u)
          .then((r) => (r.ok ? r.blob() : Promise.reject(new Error(`HTTP ${r.status}`))))
          .then((b) => createImageBitmap(b))
          .then((bm) => ((wide[u] = bm.width > bm.height), bm)),
      );
    }
    return bitmaps.get(u);
  }

  function texture(i) {
    if (i < 0 || i >= pages.length) return null;
    const have = textures.get(i);
    if (have && have.n !== span(i)) {
      renderer?.release(have); // the pairing changed once the next page loaded
      textures.delete(i);
    } else if (have || !renderer) return have ?? null;
    const my = gen;
    const both = spread && i + 1 < pages.length ? [bitmap(i), bitmap(i + 1)] : [bitmap(i)];
    Promise.all(both).then(
      (bms) => {
        if (my !== gen || !renderer || textures.has(i)) return;
        const n = span(i);
        if (n === 1) return textures.set(i, { ...renderer.upload(bms[0]), n }), draw();
        const { img, spine } = pair(...(rtl ? [bms[1], bms[0]] : bms));
        textures.set(i, { ...renderer.upload(img), n, spine });
        draw();
      },
      (e) => {
        bitmaps.delete(pages[i]);
        if (my === gen && i === idx) error = `Page ${i + 1} failed to load: ${e.message}`;
      },
    );
    return null;
  }

  /** Two pages side by side at one height, left to right as seen; spine: where they meet (0..1). */
  function pair(a, b) {
    const h = Math.max(a.height, b.height);
    const wa = Math.round((a.width * h) / a.height);
    const wb = Math.round((b.width * h) / b.height);
    const c = new OffscreenCanvas(wa + wb, h);
    const x = c.getContext("2d");
    x.drawImage(a, 0, 0, wa, h);
    x.drawImage(b, wa, 0, wb, h);
    return { img: c, spine: wa / (wa + wb) };
  }

  // Limit: keeps 3 behind / 6 ahead (two spreads); widen if fast readers outrun the source.
  function evict() {
    for (const [i, t] of textures) {
      if (i < idx - 3 || i > idx + 6) {
        renderer?.release(t);
        textures.delete(i);
      }
    }
    for (const [u, p] of bitmaps) {
      const i = pages.indexOf(u);
      if (i < idx - 3 || i > idx + 6) {
        p.then((b) => b.close(), () => {});
        bitmaps.delete(u);
      }
    }
  }

  function clearImages() {
    for (const t of textures.values()) renderer?.release(t);
    textures.clear();
    for (const p of bitmaps.values()) p.then((b) => b.close(), () => {});
    bitmaps.clear();
  }

  // ---- page turning ----
  let turn = null; // { fwd, t, g: gesture, target }
  let raf = 0;
  const easeInOut = (k) => (k < 0.5 ? 2 * k * k : 1 - (-2 * k + 2) ** 2 / 2);
  const easeOut = (k) => 1 - (1 - k) ** 3;

  function draw() {
    if (!renderer || mode !== "curl" || !pages.length) return;
    evict();
    if (turn) {
      renderer.draw(texture(turn.a), texture(turn.b), turn.t, rtl, turn.g);
    } else {
      renderer.draw(texture(idx), null, 0, rtl, { auto: true });
    }
    curReady = textures.has(idx);
    for (const i of [after(idx), after(after(idx)), before(idx)]) texture(i); // preload
  }

  function animate(to, ms, ease, done) {
    const from = turn.t;
    const t0 = performance.now();
    turn.target = to;
    cancelAnimationFrame(raf);
    const step = (now) => {
      const k = Math.min(1, (now - t0) / ms);
      turn.t = from + (to - from) * ease(k);
      draw();
      if (k < 1) raf = requestAnimationFrame(step);
      else done();
    };
    raf = requestAnimationFrame(step);
  }

  function finish(completed) {
    if (completed) idx = turn.fwd ? turn.b : turn.a;
    turn = null;
    draw();
  }

  /** Lands a turn still in motion at once, so a new one can start. */
  function settle() {
    if (!turn) return;
    cancelAnimationFrame(raf);
    finish(turn.target != null && turn.target === (turn.fwd ? 1 : 0));
  }

  function next() {
    if (mode === "webtoon") return strip?.scrollBy({ top: strip.clientHeight * 0.85, behavior: "smooth" });
    settle();
    if (after(idx) > pages.length - 1) return nextChapter();
    autoTurn(true);
  }

  /** The view turning away (a) and the one under it (b), both by first page. */
  const ends = (fwd) => (fwd ? { a: idx, b: after(idx) } : { a: before(idx), b: idx });

  function autoTurn(fwd) {
    turn = { ...ends(fwd), fwd, t: fwd ? 0 : 1, g: { auto: true } };
    const ms = TURN_MS[settings.turnSpeed] ?? TURN_MS.normal;
    if (!ms) return finish(true);
    animate(fwd ? 1 : 0, ms, easeInOut, () => finish(true));
  }

  function prev() {
    if (mode === "webtoon") return strip?.scrollBy({ top: -strip.clientHeight * 0.85, behavior: "smooth" });
    settle();
    if (idx <= 0) return prevChapter();
    autoTurn(false);
  }

  function goTo(i) {
    settle();
    idx = Math.max(0, Math.min(pages.length - 1, i));
    if (mode === "webtoon") strip?.children[idx]?.scrollIntoView();
    else draw();
  }

  // Drag: the page's edge follows the pointer, as in the fork.
  let drag = null;

  function down(e) {
    if (e.button !== 0) return;
    settle();
    drag = { x0: e.clientX, y0: e.clientY, moved: false, last: null, v: 0 };
    canvas.setPointerCapture(e.pointerId);
  }

  function move(e) {
    if (!drag) return;
    const r = canvas.getBoundingClientRect();
    const sdx = e.clientX - drag.x0;
    if (!drag.moved && Math.abs(sdx) < 6) return;
    drag.moved = true;
    const cdx = rtl ? -sdx : sdx;
    const now = performance.now();
    if (drag.last) drag.v = (cdx - drag.last.x) / Math.max(1, now - drag.last.t);
    drag.last = { x: cdx, t: now };
    const fwd = cdx < 0;
    if (fwd ? after(idx) > pages.length - 1 : idx <= 0) {
      turn = null;
      return draw();
    }
    const f = Math.min(1, Math.abs(cdx) / r.width);
    turn = {
      ...(turn?.fwd === fwd ? { a: turn.a, b: turn.b } : ends(fwd)),
      fwd,
      t: fwd ? f : 1 - f,
      g: { held: true, grabY: (drag.y0 - r.top) / r.height, fingerDy: (e.clientY - drag.y0) / r.height },
    };
    draw();
  }

  function up(e) {
    if (!drag) return;
    const d = drag;
    drag = null;
    if (!d.moved) return click(e);
    if (!turn) return;
    const progress = turn.fwd ? turn.t : 1 - turn.t;
    const flick = turn.fwd ? d.v < -0.5 : d.v > 0.5;
    const complete = progress > 0.35 || flick;
    turn.g = { ...turn.g, held: false, releaseT: turn.t };
    const to = complete === turn.fwd ? 1 : 0;
    animate(to, 200 + 400 * Math.abs(to - turn.t), easeOut, () => finish(complete));
  }

  function click(e) {
    const r = e.currentTarget.getBoundingClientRect();
    const x = (e.clientX - r.left) / r.width;
    if (x < 0.3) rtl ? next() : prev();
    else if (x > 0.7) rtl ? prev() : next();
    else ui = !ui;
  }

  let lastWheel = 0;
  function wheel(e) {
    const now = performance.now();
    if (now - lastWheel < 300 || Math.abs(e.deltaY) < 4) return;
    lastWheel = now;
    e.deltaY > 0 ? next() : prev();
  }

  function key(e) {
    if (document.activeElement?.tagName === "INPUT" && document.activeElement.type !== "range") return;
    const k = e.key;
    if (k === "ArrowLeft") rtl && mode === "curl" ? next() : prev();
    else if (k === "ArrowRight") rtl && mode === "curl" ? prev() : next();
    else if (k === " " || k === "PageDown" || (k === "ArrowDown" && mode === "curl")) next();
    else if (k === "PageUp" || (k === "ArrowUp" && mode === "curl")) prev();
    else if (k === "f" || k === "F11") toggleFull();
    else if (k === "Home") goTo(0);
    else if (k === "End") goTo(pages.length - 1);
    else return;
    e.preventDefault();
  }

  async function toggleFull() {
    if (!win) return;
    full = !(await win.isFullscreen());
    await win.setFullscreen(full);
    draw();
  }

  // ---- chapters and progress ----
  let pending = null;
  let saveTimer = 0;

  function flush() {
    clearTimeout(saveTimer);
    if (!pending) return;
    const { id, patch } = pending;
    pending = null;
    api.updateChapter(id, patch).catch(() => {});
  }

  $effect(() => {
    const i = idx;
    const n = pages.length;
    if (!n || loading) return;
    pending = { id: chId, patch: i >= n - 1 ? { lastPageRead: i, isRead: true } : { lastPageRead: i } };
    clearTimeout(saveTimer);
    saveTimer = setTimeout(flush, 500);
  });

  async function loadChapter(id, start) {
    flush();
    gen++;
    const my = gen;
    cancelAnimationFrame(raf);
    turn = null;
    clearImages();
    loading = true;
    error = "";
    chId = id;
    pages = [];
    try {
      const p = await api.pages(id);
      if (my !== gen) return;
      const c = chapters.find((c) => c.id === id);
      pages = p;
      idx = start === "last" ? p.length - 1 : (start ?? (c && !c.isRead ? Math.min(c.lastPageRead, p.length - 1) : 0));
    } catch (e) {
      if (my === gen) error = e.message;
    } finally {
      if (my === gen) loading = false;
    }
    await tick();
    if (mode === "webtoon") strip?.children[idx]?.scrollIntoView();
    draw();
  }

  function nextChapter() {
    const n = chapters[chIndex + 1];
    if (n) {
      // Count this chapter as finished; loadChapter flushes it before switching.
      pending = { id: chId, patch: { lastPageRead: Math.max(0, pages.length - 1), isRead: true } };
      loadChapter(n.id, 0);
    } else flash("You're all caught up.");
  }

  function prevChapter() {
    const p = chapters[chIndex - 1];
    if (p) loadChapter(p.id, "last");
    else flash("This is the first chapter.");
  }

  let toastTimer = 0;
  function flash(msg) {
    toast = msg;
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => (toast = ""), 2200);
  }

  function setMode(m) {
    settings.readerMode = m;
    tick().then(() => (m === "webtoon" ? strip?.children[idx]?.scrollIntoView() : draw()));
  }

  function setRtl(v) {
    settings.rtl = v;
    for (const t of textures.values()) renderer?.release(t);
    textures.clear(); // spreads swap sides
    tick().then(draw);
  }

  $effect(() => {
    const c = rgb(bg);
    renderer?.setBackground(c);
    draw();
  });

  // ---- canvas lifecycle (mounted only in page-curl mode) ----
  function gl(node) {
    canvas = node;
    try {
      renderer = createCurlRenderer(node, rgb(bg));
    } catch (e) {
      error = `Page curl needs WebGL2: ${e.message}`;
      return;
    }
    const ro = new ResizeObserver(() => {
      const dpr = devicePixelRatio || 1;
      node.width = Math.round(node.clientWidth * dpr);
      node.height = Math.round(node.clientHeight * dpr);
      for (const t of textures.values()) renderer.release(t);
      textures.clear(); // re-fit pages to the new size
      draw();
    });
    ro.observe(node);
    return {
      destroy() {
        ro.disconnect();
        for (const t of textures.values()) renderer?.release(t);
        textures.clear();
        renderer?.dispose();
        renderer = null;
      },
    };
  }

  // ---- long strip ----
  let strip = $state();
  // Tap a page: bottom third scrolls down, top third up, the middle shows or hides the menu.
  function stripTap(e) {
    if (e.target.tagName !== "IMG") return;
    const r = strip.getBoundingClientRect();
    const y = (e.clientY - r.top) / r.height;
    if (y > 2 / 3) next();
    else if (y < 1 / 3) prev();
    else ui = !ui;
  }
  // Pinch zooms the strip in and out by changing its width (the same setting as in Settings),
  // keeping the point between the fingers in place.
  function pinch(node) {
    let p = null;
    const gap = (t) => Math.hypot(t[0].clientX - t[1].clientX, t[0].clientY - t[1].clientY);
    const start = (e) => {
      if (e.touches.length !== 2) return (p = null);
      const img = node.querySelector("img");
      p = { d: gap(e.touches), w: img?.clientWidth || settings.stripWidth };
    };
    const move = (e) => {
      if (!p || e.touches.length !== 2) return;
      e.preventDefault();
      const w = Math.round(Math.min(node.clientWidth, Math.max(160, (p.w * gap(e.touches)) / p.d)));
      const old = node.querySelector("img")?.clientWidth || w;
      if (w === old) return;
      const y = (e.touches[0].clientY + e.touches[1].clientY) / 2 - node.getBoundingClientRect().top;
      const top = node.scrollTop;
      settings.stripWidth = w;
      tick().then(() => (node.scrollTop = (top + y) * (w / old) - y));
    };
    node.addEventListener("touchstart", start, { passive: true });
    node.addEventListener("touchmove", move, { passive: false });
    node.addEventListener("touchend", start, { passive: true });
    return {
      destroy() {
        node.removeEventListener("touchstart", start);
        node.removeEventListener("touchmove", move);
        node.removeEventListener("touchend", start);
      },
    };
  }
  function watch(node) {
    const io = new IntersectionObserver(
      (es) => {
        for (const e of es) if (e.isIntersecting) idx = +e.target.dataset.i;
      },
      { root: strip, rootMargin: "-50% 0px -50% 0px" },
    );
    io.observe(node);
    return { destroy: () => io.disconnect() };
  }

  loadChapter(chapterId);
  setTimeout(() => (ui = false), 2500);

  // Android: volume down/up page forward/back (MainActivity sends them while this is open).
  window.imuVolume = (d) => (d > 0 ? next() : prev());
  window.ImuManga?.volumeKeys?.(true);

  onDestroy(() => {
    window.ImuManga?.volumeKeys?.(false);
    delete window.imuVolume;
    flush();
    cancelAnimationFrame(raf);
    clearImages();
    if (full) win?.setFullscreen(false);
  });
</script>

<svelte:window onkeydown={key} />

<div class="reader" class:full class:android bind:clientWidth={readerW} style="background: {bg}; --strip-w: {settings.stripWidth}px">
  {#if mode === "curl"}
    <canvas
      use:gl
      onpointerdown={down}
      onpointermove={move}
      onpointerup={up}
      onpointercancel={up}
      onwheel={wheel}
    ></canvas>
    {#if !loading && !curReady && !error}<div class="center"><div class="spinner"></div></div>{/if}
  {:else}
    <div class="strip scroll" bind:this={strip} use:pinch onclick={stripTap} role="presentation">
      {#each pages as p, i (p)}
        <img
          src={p}
          alt="Page {i + 1}"
          data-i={i}
          use:watch
          loading={Math.abs(i - idx) < 3 ? "eager" : "lazy"}
          onload={(e) => (e.currentTarget.style.minHeight = "0")}
        />
      {/each}
      {#if pages.length}
        <div class="strip-end">
          {#if chapters[chIndex + 1]}
            <button class="primary" onclick={nextChapter}>Next: {chapters[chIndex + 1].name}</button>
          {:else}<span class="muted">You're all caught up.</span>{/if}
        </div>
      {/if}
    </div>
  {/if}

  {#if loading}<div class="center"><div class="spinner"></div></div>{/if}
  {#if error}
    <div class="center">
      <div class="err">
        <p>{error}</p>
        <button onclick={() => (error = "", pages.length ? draw() : loadChapter(chId))}>Retry</button>
      </div>
    </div>
  {/if}
  {#if toast}<div class="toast">{toast}</div>{/if}

  <div class="bar top" class:show={ui}>
    <button class="ghost" onclick={back} aria-label="Close reader">←</button>
    <div class="titles">
      <div class="t1">{manga.title}</div>
      <div class="t2">{chapter?.name ?? ""}</div>
    </div>
    <div class="seg">
      <button class:on={mode === "curl"} onclick={() => setMode("curl")}>Page curl</button>
      <button class:on={mode === "webtoon"} onclick={() => setMode("webtoon")}>Long strip</button>
    </div>
    {#if mode === "curl"}
      <div class="seg">
        <button class:on={rtl} onclick={() => setRtl(true)} title="Right to left (manga)">RTL</button>
        <button class:on={!rtl} onclick={() => setRtl(false)} title="Left to right (comics)">LTR</button>
      </div>
    {/if}
    <button class="ghost" onclick={toggleFull} title="Fullscreen (F)">{full ? "Exit fullscreen" : "Fullscreen"}</button>
  </div>

  <div class="bar bottom" class:show={ui}>
    <button class="ghost" onclick={prevChapter} disabled={chIndex <= 0}>⏮ Prev chapter</button>
    <input
      type="range"
      min="0"
      max={Math.max(0, pages.length - 1)}
      value={idx}
      oninput={(e) => goTo(+e.currentTarget.value)}
      style="direction: {rtl && mode === 'curl' ? 'rtl' : 'ltr'}"
    />
    <button class="ghost" onclick={nextChapter} disabled={chIndex >= chapters.length - 1}>Next chapter ⏭</button>
  </div>

  {#if pages.length && settings.pageNumber}<div class="counter">{idx + 1} / {pages.length}</div>{/if}
</div>

<style>
  .reader {
    position: fixed;
    inset: 36px 0 0 0;
    background: #0e0e11;
    z-index: 10;
    overflow: hidden;
  }
  .reader.full { top: 0; }
  /* No title bar there; keep the bars and page counter off the status and gesture bars. */
  .reader.android { top: env(safe-area-inset-top); bottom: env(safe-area-inset-bottom); }
  canvas { width: 100%; height: 100%; display: block; touch-action: none; cursor: grab; }
  canvas:active { cursor: grabbing; }

  .strip { display: flex; flex-direction: column; align-items: center; }
  .strip img { width: min(100%, var(--strip-w)); min-height: 40vh; display: block; flex: none; }
  .strip-end { padding: 60px 20px 120px; }

  .center { position: absolute; inset: 0; display: grid; place-items: center; pointer-events: none; }
  .err { pointer-events: auto; text-align: center; background: var(--panel); padding: 20px 28px; border-radius: var(--radius); max-width: 460px; }
  .toast {
    position: absolute; left: 50%; bottom: 80px; transform: translateX(-50%);
    background: var(--raised); border: 1px solid var(--line); padding: 8px 18px; border-radius: 20px;
  }

  .bar {
    position: absolute; left: 0; right: 0;
    display: flex; align-items: center; gap: 12px;
    padding: 10px 16px;
    background: color-mix(in srgb, var(--panel) 88%, transparent);
    backdrop-filter: blur(12px);
    transition: transform 0.2s ease, opacity 0.2s ease;
    opacity: 0;
    pointer-events: none;
  }
  .bar.show { opacity: 1; transform: none; pointer-events: auto; }
  .top { top: 0; border-bottom: 1px solid var(--line); transform: translateY(-100%); }
  .bottom { bottom: 0; border-top: 1px solid var(--line); transform: translateY(100%); }
  .titles { flex: 1; min-width: 0; }
  .t1 { font-weight: 600; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .t2 { font-size: 12px; color: var(--dim); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .seg { display: flex; background: var(--panel); border: 1px solid var(--line); border-radius: 9px; padding: 3px; }
  .seg button { border: 0; background: none; padding: 4px 10px; border-radius: 6px; color: var(--dim); font-size: 13px; }
  .seg button.on { background: var(--hover); color: var(--text); }
  .bottom input { flex: 1; accent-color: var(--accent); padding: 0; border: 0; background: none; }

  .counter {
    position: absolute; bottom: 10px; left: 50%; transform: translateX(-50%);
    font-size: 12px; color: var(--dim);
    background: rgba(0, 0, 0, 0.5); padding: 2px 10px; border-radius: 10px;
    pointer-events: none;
  }
  .bar.show ~ .counter { opacity: 0; }
</style>
