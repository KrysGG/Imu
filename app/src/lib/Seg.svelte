<script>
  /** Segmented control. options: [[value, label], ...] */
  let { value = $bindable(), options, onchange } = $props();
</script>

<div class="seg">
  {#each options as [v, label]}
    <button class:on={value === v} onclick={() => ((value = v), onchange?.(v))}>{label}</button>
  {/each}
</div>

<style>
  .seg { display: flex; flex: none; background: var(--bg); border: 1px solid var(--line); border-radius: 9px; padding: 3px; }
  button { border: 0; background: none; padding: 5px 12px; border-radius: 6px; color: var(--dim); font-size: 13px; }
  button:hover { color: var(--text); background: none; }
  button.on { background: var(--accent-soft); color: var(--text); font-weight: 600; }
</style>
