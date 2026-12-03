<script>
  import { settings, setFocus, FOCUS } from "./settings.svelte.js";

  // First launch: what you mostly watch, and whether to show anime at all.
  let focus = $state(settings.focus);
  let showAnime = $state(settings.showAnime);

  function done() {
    setFocus(focus);
    settings.showAnime = focus === "anime" || showAnime;
    settings.setupDone = true;
  }
</script>

<div class="backdrop">
  <div class="dialog" role="dialog" aria-modal="true" aria-labelledby="setup-title">
    <img src="/icon.png" alt="" class="logo" />
    <h1 id="setup-title">Welcome to Imu</h1>
    <p class="muted">What do you mostly watch? Imu puts it first on Home. You can change this later in Settings.</p>

    <div class="choices">
      {#each FOCUS as [id, label, about, icon] (id)}
        <button class="choice" class:on={focus === id} onclick={() => (focus = id)} aria-pressed={focus === id}>
          <svg viewBox="0 0 24 24"><path d={icon} /></svg>
          <b>{label}</b>
          <span>{about}</span>
        </button>
      {/each}
    </div>

    <label class="row" class:disabled={focus === "anime"}>
      <div><b>Show anime</b><span>{focus === "anime" ? "Always on when anime is your focus." : "Turn off to hide the Anime tab and anime lists."}</span></div>
      <input type="checkbox" class="switch" checked={focus === "anime" || showAnime} disabled={focus === "anime"} onchange={(e) => (showAnime = e.currentTarget.checked)} />
    </label>

    <button class="start" onclick={done}>Get started</button>
  </div>
</div>

<style>
  .backdrop {
    position: fixed; inset: 36px 0 0; z-index: 50; display: grid; place-items: center;
    background: color-mix(in srgb, var(--bg) 80%, transparent);
  }
  .dialog {
    width: min(560px, calc(100vw - 40px)); padding: 28px; text-align: center;
    background: var(--panel); border: 1px solid var(--line); border-radius: 16px;
    box-shadow: 0 20px 60px rgba(0, 0, 0, 0.45);
  }
  .logo { width: 48px; height: 48px; }
  h1 { margin: 10px 0 6px; font-size: 22px; }
  p { margin: 0 0 20px; font-size: 14px; }
  .choices { display: grid; grid-template-columns: repeat(3, 1fr); gap: 10px; margin-bottom: 16px; }
  .choice {
    display: flex; flex-direction: column; align-items: center; gap: 6px; padding: 16px 10px;
    background: var(--bg); border: 1px solid var(--line); border-radius: 12px; color: var(--text);
  }
  .choice:hover { background: var(--hover); }
  .choice.on { border-color: var(--accent); background: var(--accent-soft); }
  .choice svg { width: 28px; height: 28px; fill: none; stroke: currentColor; stroke-width: 1.7; stroke-linejoin: round; stroke-linecap: round; }
  .choice.on svg { color: var(--accent); }
  .choice span { font-size: 12px; color: var(--dim); }
  .row {
    display: flex; align-items: center; justify-content: space-between; gap: 16px; text-align: left;
    padding: 12px 14px; background: var(--bg); border: 1px solid var(--line); border-radius: 12px; cursor: pointer;
  }
  .row > div { display: flex; flex-direction: column; }
  .row span { font-size: 12px; color: var(--dim); }
  .row.disabled { cursor: default; opacity: 0.6; }
  .start { margin-top: 20px; width: 100%; padding: 11px; font-weight: 600; background: var(--accent); border-color: var(--accent); color: #fff; }
  .start:hover { background: var(--accent); filter: brightness(1.1); }
</style>
