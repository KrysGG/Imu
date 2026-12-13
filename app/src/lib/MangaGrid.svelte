<script>
  import { cover } from "./api.js";
  import { push } from "./nav.svelte.js";
  import { settings } from "./settings.svelte.js";

  /**
   * shelves/onsend are optional: given them, covers get a "Send to" button on hover.
   * onsend(manga, shelfId) moves it to that shelf; shelfId null takes it off its shelf, "remove"
   * takes it out of the library.
   */
  let { mangas, shelves = null, onsend = null, onopen = null } = $props();

  let menuFor = $state(null);
  const open = (m) => (onopen ? onopen(m) : push({ type: "manga", id: m.id }));
  const onShelf = (m, s) => m.categories?.nodes.some((c) => c.id === s.id);

  function pick(e, m, target) {
    e.stopPropagation();
    menuFor = null;
    onsend(m, target);
  }
</script>

<div class="grid">
  {#each mangas as m (m.id)}
    <div
      class="card"
      role="button"
      tabindex="0"
      title={m.title}
      onclick={() => open(m)}
      onkeydown={(e) => e.key === "Enter" && open(m)}
      onmouseleave={() => menuFor === m.id && (menuFor = null)}
    >
      <div class="cover">
        {#if m.thumbnailUrl}<img src={cover(m)} alt="" loading="lazy" />{/if}
        {#if m.unreadCount && settings.unreadBadges}<span class="badge">{m.unreadCount}</span>{/if}
        {#if m.inLibrary && !shelves}<span class="lib">In library</span>{/if}

        {#if shelves}
          <button
            class="glass send"
            class:open={menuFor === m.id}
            onclick={(e) => (e.stopPropagation(), (menuFor = menuFor === m.id ? null : m.id))}
          >
            Send to
            <svg viewBox="0 0 24 24"><path d="M6 9l6 6 6-6" /></svg>
          </button>
          {#if menuFor === m.id}
            <div class="glass menu" role="menu">
              {#each shelves as s (s.id)}
                {@const here = onShelf(m, s)}
                <button role="menuitem" class:here onclick={(e) => pick(e, m, here ? null : s.id)}>
                  <span class="check">{here ? "✓" : ""}</span>{s.name}
                </button>
              {/each}
              <hr />
              <button role="menuitem" class="danger" onclick={(e) => pick(e, m, "remove")}>
                <span class="check"></span>Remove from library
              </button>
            </div>
          {/if}
        {/if}
      </div>
      <div class="title">{m.title}</div>
    </div>
  {/each}
</div>

<style>
  .grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(var(--cover-w, 150px), 1fr));
    gap: 22px 18px;
    padding: 4px var(--gutter) 28px;
  }
  .card { cursor: pointer; display: flex; flex-direction: column; gap: 8px; min-width: 0; outline: none; }
  .cover {
    position: relative;
    aspect-ratio: 2 / 3;
    border-radius: var(--radius);
    overflow: hidden;
    background: var(--raised);
    box-shadow: 0 4px 14px rgba(0, 0, 0, 0.35);
    transition: transform 0.15s ease, box-shadow 0.15s ease;
  }
  .card:hover .cover, .card:focus-visible .cover {
    transform: translateY(-3px);
    box-shadow: 0 10px 24px rgba(0, 0, 0, 0.5), 0 0 0 2px var(--accent);
  }
  img { width: 100%; height: 100%; object-fit: cover; display: block; }
  .badge {
    position: absolute; top: 8px; left: 8px;
    background: var(--accent); color: #fff;
    font-size: 12px; font-weight: 700;
    padding: 1px 8px; border-radius: 20px;
  }
  .lib {
    position: absolute; bottom: 0; inset-inline: 0;
    background: linear-gradient(transparent, rgba(0, 0, 0, 0.8));
    color: #fff; font-size: 11px; font-weight: 600; padding: 16px 8px 6px;
  }

  /* Frosted glass over the cover art. Always light-on-dark: it sits on artwork, not on the theme. */
  .glass {
    background: rgba(18, 18, 24, 0.42);
    backdrop-filter: blur(14px) saturate(1.4);
    -webkit-backdrop-filter: blur(14px) saturate(1.4);
    border: 1px solid rgba(255, 255, 255, 0.18);
    color: #fff;
  }
  .send {
    position: absolute; left: 50%; bottom: 10px;
    transform: translate(-50%, 6px);
    display: flex; align-items: center; gap: 4px;
    padding: 5px 10px 5px 14px; border-radius: 20px;
    font-size: 12.5px; font-weight: 600; white-space: nowrap;
    opacity: 0;
    transition: opacity 0.15s ease, transform 0.15s ease, background 0.15s;
  }
  .card:hover .send, .card:focus-within .send, .send.open { opacity: 1; transform: translate(-50%, 0); }
  @media (hover: none) { .send { opacity: 1; transform: translate(-50%, 0); } }
  .send:hover, .send.open { background: rgba(18, 18, 24, 0.62); }
  .send svg { width: 14px; height: 14px; fill: none; stroke: currentColor; stroke-width: 2.2; stroke-linecap: round; stroke-linejoin: round; }

  .menu {
    position: absolute; left: 8px; right: 8px; bottom: 46px;
    border-radius: 12px; padding: 5px;
    display: flex; flex-direction: column;
    animation: pop 0.12s ease-out;
  }
  @keyframes pop { from { opacity: 0; transform: translateY(4px); } }
  .menu button {
    display: flex; align-items: center; gap: 6px;
    background: none; border: 0; border-radius: 8px;
    padding: 6px 8px; text-align: left; font-size: 13px; color: #fff;
  }
  .menu button:hover { background: rgba(255, 255, 255, 0.14); }
  .menu .here { font-weight: 600; }
  .menu .danger { color: #ff9aa6; }
  .check { width: 14px; flex: none; color: var(--accent); }
  hr { border: 0; border-top: 1px solid rgba(255, 255, 255, 0.15); margin: 4px 6px; }

  .title {
    font-size: 13px; font-weight: 500;
    display: -webkit-box; -webkit-line-clamp: 2; line-clamp: 2; -webkit-box-orient: vertical; overflow: hidden;
  }
</style>
