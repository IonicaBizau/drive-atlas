<script lang="ts">
  import type { SvelteMap } from "svelte/reactivity";
  import type { Group, Item } from "../lib/api";
  import { bytes, date, isImage } from "../lib/format";
  const rel = (i: Item) => "/" + i.rel_path;
  import { openItem, reveal } from "../lib/actions";
  import { browseTo } from "../lib/state.svelte";
  import FileIcon from "./FileIcon.svelte";
  import Thumb from "./Thumb.svelte";
  import Icon from "./Icon.svelte";

  let {
    group,
    selected,
    open = $bindable(false),
  }: { group: Group; selected: SvelteMap<string, Item>; open?: boolean } = $props();

  const key = (i: Item) => `${i.kind}:${i.id}`;
  const selectable = (i: Item) => i.online && !i.covered;
  const nSel = $derived(group.entries.filter((e) => selected.has(key(e))).length);
  const preview = $derived(group.entries.find((e) => e.online && e.abs_path && isImage(e.ext)));
  const allOffline = $derived(group.entries.every((e) => !e.online));
  const isPkg = $derived(group.entries.some((e) => e.is_pkg));

  function toggle(i: Item) {
    const k = key(i);
    if (selected.has(k)) selected.delete(k);
    else {
      // Never allow selecting every copy.
      const others = group.entries.filter((e) => e !== i && !selected.has(key(e)));
      if (others.length === 0) return;
      selected.set(k, i);
    }
  }
</script>

<div class="group card" class:open>
  <button class="head" onclick={() => (open = !open)}>
    {#if preview?.abs_path}
      <Thumb path={preview.abs_path} size={42} ext={preview.ext} />
    {:else}
      <FileIcon kind={group.kind} ext={group.entries[0]?.ext ?? ""} pkg={isPkg} size={42} />
    {/if}
    <div class="title">
      <div class="name ellipsis">{group.name}</div>
      <div class="sub">
        {group.copies} copies × {bytes(group.size)}
        {#if isPkg} · package{:else if group.kind === "dir"} · {group.file_count.toLocaleString()} files each{/if}
        {#if allOffline} · <span class="faint">all on disconnected drives</span>{/if}
      </div>
    </div>
    {#if nSel > 0}<span class="badge danger">{nSel} selected</span>{/if}
    <div class="waste">
      <div class="w num">{bytes(group.wasted)}</div>
      <div class="faint small">reclaimable</div>
    </div>
    <span class="chev" class:rot={open}><Icon name="chevronRight" size={16} /></span>
  </button>
  {#if open}
    <div class="entries">
      {#each group.entries as e (key(e))}
        <div class="entry" class:sel={selected.has(key(e))} class:off={!e.online}>
          <input
            type="checkbox"
            checked={selected.has(key(e))}
            disabled={!selectable(e)}
            title={!e.online ? `Connect ${e.volume_label} to remove this copy` : e.covered ? "Inside a duplicate folder — handle the folder instead" : "Select to remove"}
            onchange={() => toggle(e)}
          />
          <button class="path selectable" title={e.display_path} ondblclick={() => (e.kind === "dir" && !e.is_pkg ? browseTo(e.id) : openItem(e))}>
            <span class="ellipsis">{rel(e)}</span>
          </button>
          {#if e.covered}<span class="badge warn">inside duplicate folder</span>{/if}
          <span class="badge {e.online ? 'ok' : 'off'}"><span class="dot"></span>{e.volume_label}</span>
          <span class="date faint">{date(e.mtime)}</span>
          <button class="icon-btn" title="Show in Finder / Explorer" disabled={!e.online} onclick={() => reveal(e)}>
            <Icon name="reveal" size={16} />
          </button>
          {#if e.kind === "dir" && !e.is_pkg}
            <button class="icon-btn" title="Browse" onclick={() => browseTo(e.id)}><Icon name="folderOpen" size={16} /></button>
          {:else}
            <button class="icon-btn" title="Open" disabled={!e.online} onclick={() => openItem(e)}><Icon name="external" size={15} /></button>
          {/if}
        </div>
      {/each}
    </div>
  {/if}
</div>

<style>
  .group {
    overflow: hidden;
    transition: box-shadow 0.15s;
  }
  .group.open {
    box-shadow: var(--shadow), 0 0 0 1px var(--accent-soft);
  }
  .head {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 14px;
    padding: 12px 16px;
    text-align: left;
  }
  .head:hover {
    background: var(--bg-sunk);
  }
  .title {
    flex: 1;
    min-width: 0;
  }
  .name {
    font-weight: 620;
  }
  .sub {
    font-size: 12.5px;
    color: var(--muted);
  }
  .waste {
    text-align: right;
  }
  .w {
    font-weight: 700;
    font-size: 15px;
  }
  .small {
    font-size: 11.5px;
  }
  .chev {
    color: var(--faint);
    transition: transform 0.15s;
  }
  .chev.rot {
    transform: rotate(90deg);
  }
  .entries {
    border-top: 1px solid var(--border);
    padding: 6px 10px 10px;
  }
  .entry {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 5px 8px;
    border-radius: 9px;
  }
  .entry:hover {
    background: var(--bg-sunk);
  }
  .entry.sel {
    background: var(--danger-soft);
  }
  .entry.sel .path {
    text-decoration: line-through;
    text-decoration-color: var(--danger);
  }
  .entry.off .path {
    color: var(--muted);
  }
  .path {
    flex: 1;
    min-width: 0;
    display: flex;
    text-align: left;
    padding: 0;
    font-size: 13px;
    cursor: default;
  }
  .date {
    font-size: 12px;
    width: 92px;
    text-align: right;
  }
</style>
