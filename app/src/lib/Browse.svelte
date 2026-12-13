<script>
  import { api, url } from "./api.js";
  import { go, push } from "./nav.svelte.js";

  let sources = $state(null);
  let error = $state("");
  api.sources().then((s) => (sources = s), (e) => (error = e.message));
</script>

<div class="scroll">
  <div class="page-head"><h1>Browse</h1></div>
  {#if error}<div class="error">{error}</div>{/if}
  {#if !sources}
    <div class="spinner"></div>
  {:else if !sources.length}
    <div class="empty">
      No sources installed yet.<br /><br />
      <button class="primary" onclick={() => go("extensions")}>Go to Extensions</button>
    </div>
  {:else}
    <div class="list">
      {#each sources as s (s.id)}
        <button class="source" onclick={() => push({ type: "source", source: s })}>
          <img src={url(s.iconUrl)} alt="" />
          <span class="name">{s.displayName}</span>
          <span class="lang">{s.lang}</span>
        </button>
      {/each}
    </div>
  {/if}
</div>

<style>
  .list { display: grid; grid-template-columns: repeat(auto-fill, minmax(280px, 1fr)); gap: 10px; padding: 4px var(--gutter) 28px; }
  .source {
    display: flex; align-items: center; gap: 14px;
    padding: 12px 14px; text-align: left;
    background: var(--panel); border-radius: var(--radius);
  }
  .source:hover { border-color: var(--accent); }
  img { width: 36px; height: 36px; border-radius: 8px; }
  .name { flex: 1; min-width: 0; font-weight: 500; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .lang { color: var(--faint); text-transform: uppercase; font-size: 12px; }
</style>
