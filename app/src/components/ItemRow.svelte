<script lang="ts">
  import type { Item } from "../lib/api";
  import { bytes, date, highlight, isImage, parentPath } from "../lib/format";
  import { openItem, reveal, trashItems } from "../lib/actions";
  import { browseTo } from "../lib/state.svelte";
  import FileIcon from "./FileIcon.svelte";
  import Thumb from "./Thumb.svelte";
  import Icon from "./Icon.svelte";

  let {
    item,
    maxSize = 0,
    showDrive = true,
    showPath = true,
    checkbox = false,
    checked = $bindable(false),
    canTrash = true,
    note = "",
    query = "",
    active = false,
    onselect,
  }: {
    item: Item;
    maxSize?: number;
    showDrive?: boolean;
    showPath?: boolean;
    checkbox?: boolean;
    checked?: boolean;
    canTrash?: boolean;
    note?: string;
    /** Highlight these words in the name. */
    query?: string;
    /** Keyboard selection (search results). */
    active?: boolean;
    onselect?: (checked: boolean) => void;
  } = $props();

  let rowEl: HTMLElement;
  $effect(() => {
    if (active) rowEl?.scrollIntoView({ block: "nearest" });
  });

  const folderLike = $derived(item.kind === "dir" && !item.is_pkg);
  function primary() {
    if (folderLike) browseTo(item.id);
    else if (item.online) openItem(item);
  }
</script>

<div class="row" class:offline={!item.online} class:checked class:active bind:this={rowEl}>
  {#if checkbox}
    <input
      type="checkbox"
      bind:checked
      onchange={() => onselect?.(checked)}
      disabled={!item.online}
      title={item.online ? "Select" : `Connect ${item.volume_label} to remove`}
    />
  {/if}
  {#if item.kind === "file" && item.online && item.abs_path && isImage(item.ext)}
    <Thumb path={item.abs_path} size={34} ext={item.ext} />
  {:else}
    <FileIcon kind={item.kind} ext={item.ext} pkg={item.is_pkg} />
  {/if}
  <button class="main" ondblclick={primary} onclick={() => folderLike && browseTo(item.id)}>
    <div class="name ellipsis">
      <span class="ellipsis">{#each highlight(item.name, query) as part}{#if part.m}<mark>{part.t}</mark>{:else}{part.t}{/if}{/each}</span>
      {#if item.is_dupe}<span class="badge accent tiny">duplicate</span>{:else if item.covered}<span class="badge accent tiny">in duplicate folder</span>{/if}
      {#if item.is_pkg}<span class="badge tiny" title="A folder that works like a single file">package</span>{/if}
      {#if note}<span class="badge warn tiny">{note}</span>{/if}
    </div>
    <div class="path ellipsis selectable" title={item.display_path}>
      {#if showPath}{parentPath(item.rel_path)}{:else if item.is_pkg}{item.file_count.toLocaleString()} items inside · {date(item.mtime)}{:else if item.kind === "dir"}{item.file_count.toLocaleString()} files · {date(item.mtime)}{:else}{date(item.mtime)}{/if}
    </div>
  </button>
  {#if showDrive}
    <span class="badge {item.online ? 'ok' : 'off'}" title={item.online ? "Connected" : "Not connected — still searchable"}>
      <span class="dot"></span>{item.volume_label}
    </span>
  {/if}
  <div class="meta">
    <div class="size num">{bytes(item.size)}</div>
    {#if maxSize > 0}
      <div class="bar mini"><span style="width:{Math.max(2, (item.size / maxSize) * 100)}%;background:var(--accent)"></span></div>
    {:else}
      <div class="date">{folderLike ? `${item.file_count.toLocaleString()} files` : date(item.mtime)}</div>
    {/if}
  </div>
  <div class="acts">
    <button class="icon-btn" title="Show in Finder / Explorer" disabled={!item.online} onclick={() => reveal(item)}>
      <Icon name="reveal" size={17} />
    </button>
    {#if !folderLike}
      <button class="icon-btn" title="Open" disabled={!item.online} onclick={() => openItem(item)}>
        <Icon name="external" size={16} />
      </button>
    {/if}
    {#if item.is_pkg}
      <button class="icon-btn" title="Show package contents" onclick={() => browseTo(item.id)}>
        <Icon name="folderOpen" size={16} />
      </button>
    {/if}
    {#if canTrash}
      <button class="icon-btn danger" title="Move to Trash" disabled={!item.online} onclick={() => trashItems([item])}>
        <Icon name="trash" size={16} />
      </button>
    {/if}
  </div>
</div>

<style>
  .row {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 8px 12px;
    border-radius: 11px;
    transition: background 0.12s;
    min-height: 52px;
  }
  .row:hover {
    background: var(--bg-sunk);
  }
  .row.active {
    background: var(--accent-soft);
    box-shadow: inset 3px 0 0 var(--accent);
  }
  .row.active .acts {
    opacity: 1;
  }
  mark {
    background: color-mix(in srgb, var(--warn) 28%, transparent);
    color: inherit;
    border-radius: 3px;
    padding: 0 1px;
  }
  .row.checked {
    background: var(--danger-soft);
  }
  .row.offline .main {
    opacity: 0.72;
  }
  .main {
    flex: 1;
    min-width: 0;
    text-align: left;
    padding: 0;
    cursor: default;
  }
  .name {
    font-weight: 560;
    display: flex;
    align-items: center;
    gap: 7px;
  }
  .path {
    font-size: 12px;
    color: var(--muted);
    margin-top: 1px;
  }
  .tiny {
    height: 18px;
    font-size: 10.5px;
    padding: 0 6px;
  }
  .meta {
    width: 110px;
    text-align: right;
    flex: none;
  }
  .size {
    font-weight: 600;
  }
  .date {
    font-size: 12px;
    color: var(--muted);
  }
  .bar.mini {
    height: 5px;
    margin-top: 5px;
  }
  .acts {
    display: flex;
    gap: 2px;
    opacity: 0;
    transition: opacity 0.12s;
  }
  .row:hover .acts {
    opacity: 1;
  }
</style>
