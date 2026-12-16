<script lang="ts">
  import type { Item, SimilarPair } from "../lib/api";
  import { ago, bytes, plural } from "../lib/format";
  import { reveal } from "../lib/actions";
  import { browseTo } from "../lib/state.svelte";
  import Icon from "./Icon.svelte";

  let { pair }: { pair: SimilarPair } = $props();
  const pct = $derived(Math.round(pair.similarity * 100));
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

<div class="card pair">
  {@render side(pair.a, pair.a_only_files)}
  <div class="mid">
    <div class="ring" style="--p:{pct}">
      <span>{pct}%</span>
    </div>
    <div class="faint small center">{plural(pair.shared_files, "file")} · {bytes(pair.shared_bytes)} in common</div>
  </div>
  {@render side(pair.b, pair.b_only_files)}
</div>

<style>
  .pair {
    display: grid;
    grid-template-columns: 1fr 150px 1fr;
    gap: 12px;
    padding: 14px 16px;
    align-items: center;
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
