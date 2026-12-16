<script lang="ts">
  import { api, type FolderDiff, type Item, type SimilarPair } from "../lib/api";
  import { ago, bytes, plural } from "../lib/format";
  import { openItem, reveal } from "../lib/actions";
  import { browseTo } from "../lib/state.svelte";
  import Icon from "./Icon.svelte";

  let { pair, initiallyOpen = false }: { pair: SimilarPair; initiallyOpen?: boolean } = $props();
  const pct = $derived(Math.round(pair.similarity * 100));
  let diff = $state<FolderDiff | null>(null);
  let open = $state(false);
  async function toggle() {
    open = !open;
    if (open && !diff) diff = await api.folderDiff(pair.a.id, pair.b.id);
  }
  $effect(() => {
    if (initiallyOpen && !open) toggle();
  });
</script>

{#snippet side(i: Item, only: number)}
  <div class="side">
    <div class="sn">
      <Icon name="folder" size={16} />
      <button class="name ellipsis" onclick={() => browseTo(i.id)} title={i.display_path}>{i.name}</button>
    </div>
    <div class="faint small ellipsis" title={i.display_path}>/{i.rel_path}</div>
    <div class="meta">
      <span class="badge {i.online ? 'ok' : 'off'}"><span class="dot"></span>{i.volume_label}</span>
      <span class="faint small">{bytes(i.size)} · modified {ago(i.mtime)}</span>
    </div>
    <div class="only small">
      {#if only > 0}<span class="badge warn">{plural(only, "file")} only here</span>{:else}<span class="badge accent">nothing unique</span>{/if}
      <div class="spacer"></div>
      <button class="icon-btn" title="Show in Finder / Explorer" disabled={!i.online} onclick={() => reveal(i)}><Icon name="reveal" size={15} /></button>
      <button class="icon-btn" title="Browse" onclick={() => browseTo(i.id)}><Icon name="folderOpen" size={15} /></button>
    </div>
  </div>
{/snippet}

{#snippet files(list: Item[], empty: string)}
  {#if list.length === 0}
    <div class="faint small none">{empty}</div>
  {:else}
    {#each list as f (f.id)}
      <button class="df" ondblclick={() => f.online && openItem(f)} title={f.display_path}>
        <span class="ellipsis">{f.name}</span><span class="faint num">{bytes(f.size)}</span>
      </button>
    {/each}
  {/if}
{/snippet}

<div class="card wrap">
  <div class="pair">
    {@render side(pair.a, pair.a_only_files)}
    <div class="mid">
      <div class="ring" style="--p:{pct}">
        <span>{pct}%</span>
      </div>
      <div class="faint small center">{plural(pair.shared_files, "file")} · {bytes(pair.shared_bytes)} in common</div>
      <button class="btn sm ghost" onclick={toggle}>{open ? "Hide" : "Show"} differences</button>
    </div>
    {@render side(pair.b, pair.b_only_files)}
  </div>
  {#if open}
    <div class="diff fade-up">
      {#if !diff}
        <div class="skeleton" style="height:60px;grid-column:1/-1"></div>
      {:else}
        <div>
          <div class="dh">Only in <b>{pair.a.name}</b></div>
          {@render files(diff.only_a, "Nothing — everything here is also on the other side.")}
        </div>
        <div class="dmid">
          <div class="dh">Changed</div>
          {#if diff.changed.length === 0}
            <div class="faint small none">No conflicting versions.</div>
          {:else}
            {#each diff.changed as [x, y] (x.id)}
              <div class="chg"><span class="ellipsis">{x.name}</span><span class="faint num">{bytes(x.size)} ↔ {bytes(y.size)}</span></div>
            {/each}
          {/if}
          <div class="faint small" style="margin-top:8px">{plural(diff.same, "identical file")}</div>
        </div>
        <div>
          <div class="dh">Only in <b>{pair.b.name}</b></div>
          {@render files(diff.only_b, "Nothing — everything here is also on the other side.")}
        </div>
      {/if}
    </div>
  {/if}
</div>

<style>
  .pair {
    display: grid;
    grid-template-columns: 1fr 170px 1fr;
    gap: 12px;
    padding: 14px 16px;
    align-items: center;
  }
  .diff {
    display: grid;
    grid-template-columns: 1fr 170px 1fr;
    gap: 12px;
    padding: 12px 16px 14px;
    border-top: 1px solid var(--border);
    max-height: 320px;
    overflow: auto;
  }
  .dh {
    font-size: 12px;
    font-weight: 600;
    color: var(--muted);
    margin-bottom: 6px;
    text-transform: uppercase;
    letter-spacing: 0.03em;
  }
  .df,
  .chg {
    display: flex;
    justify-content: space-between;
    gap: 10px;
    width: 100%;
    padding: 3px 6px;
    border-radius: 6px;
    font-size: 12.5px;
    text-align: left;
  }
  .df:hover {
    background: var(--bg-sunk);
  }
  .dmid {
    text-align: center;
  }
  .chg {
    color: var(--warn);
  }
  .none {
    padding: 3px 6px;
  }
  .side {
    min-width: 0;
    display: grid;
    gap: 5px;
  }
  .sn {
    display: flex;
    align-items: center;
    gap: 7px;
    color: var(--accent);
    min-width: 0;
  }
  .name {
    font-weight: 620;
    color: var(--text);
    padding: 0;
    text-align: left;
  }
  .name:hover {
    text-decoration: underline;
  }
  .meta,
  .only {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .small {
    font-size: 12px;
  }
  .mid {
    display: grid;
    justify-items: center;
    gap: 6px;
  }
  .ring {
    --p: 50;
    width: 64px;
    height: 64px;
    border-radius: 50%;
    display: grid;
    place-items: center;
    background: conic-gradient(var(--accent) calc(var(--p) * 1%), var(--bg-sunk) 0);
  }
  .ring span {
    width: 50px;
    height: 50px;
    border-radius: 50%;
    background: var(--bg-elev);
    display: grid;
    place-items: center;
    font-weight: 750;
    font-size: 14px;
  }
  .center {
    text-align: center;
  }
</style>
