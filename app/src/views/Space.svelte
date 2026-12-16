<script lang="ts">
  import { api, type CategoryStat, type DirListing, type Item, type TreeNode, type VolumeStat } from "../lib/api";
  import { bytes, CATEGORY_COLORS, count, plural } from "../lib/format";
  import { browseTo, toast, ui } from "../lib/state.svelte";
  import Treemap from "../components/Treemap.svelte";
  import ItemRow from "../components/ItemRow.svelte";
  import Icon from "../components/Icon.svelte";
  import Sparkline from "../components/Sparkline.svelte";
  import SelectBar from "../components/SelectBar.svelte";
  import { SvelteMap } from "svelte/reactivity";
  import { date } from "../lib/format";
  import type { HistoryPoint } from "../lib/api";

  let vols = $state<VolumeStat[]>([]);
  let dirId = $state<number | null>(null);
  let listing = $state<DirListing | null>(null);
  let nodes = $state<TreeNode[]>([]);
  let items = $state<Item[]>([]);
  let cats = $state<CategoryStat[]>([]);
  let loadingList = $state(false);
  let hist = $state<HistoryPoint[]>([]);
  const selected = new SvelteMap<string, Item>();
  const key = (i: Item) => `${i.kind}:${i.id}`;
  function pick(i: Item, on: boolean) {
    if (on) selected.set(key(i), i);
    else selected.delete(key(i));
  }
  let chartW = $state(600);

  const LISTS = [
    { key: "largest", label: "Largest files" },
    { key: "largest_dirs", label: "Largest folders" },
    { key: "old_large", label: "Old & large" },
    { key: "installers", label: "Installers" },
    { key: "archives", label: "Archives" },
  ];

  $effect(() => {
    ui.version;
    api.summary().then((o) => {
      vols = o.volumes;
      if (ui.space.volumeId === null && o.volumes.length) {
        ui.space.volumeId = [...o.volumes].sort((a, b) => b.indexed_bytes - a.indexed_bytes)[0].id;
      }
    });
  });

  // Root of the selected drive.
  $effect(() => {
    const v = ui.space.volumeId;
    ui.version;
    if (v === null) return;
    let stale = false;
    dirId = null;
    api.listDir(null, v).then((l) => {
      if (!stale) dirId = l.dir.id;
    }).catch((e) => toast("error", "Couldn't open drive", String(e)));
    api.categories(v).then((c) => !stale && (cats = c));
    api.history(v).then((h) => !stale && (hist = h));
    return () => (stale = true);
  });

  $effect(() => {
    const d = dirId;
    ui.version;
    if (d === null) return;
    let stale = false;
    Promise.all([api.listDir(d, null), api.treemap(d)]).then(([l, t]) => {
      if (stale) return;
      listing = l;
      nodes = t;
    });
    return () => (stale = true);
  });

  $effect(() => {
    const v = ui.space.volumeId;
    const kind = ui.space.list;
    ui.version;
    let stale = false;
    loadingList = true;
    api.fileList({ kind, volume_id: v, limit: 100 })
      .then((r) => !stale && (items = r))
      .finally(() => !stale && (loadingList = false));
    return () => (stale = true);
  });

  const maxSize = $derived(items.reduce((a, i) => Math.max(a, i.size), 0));
  const catTotal = $derived(cats.reduce((a, c) => a + c.bytes, 0));
</script>

<div class="page">
  <div class="page-head">
    <div>
      <h1>Space</h1>
      <div class="sub">See what takes up room on each drive — click a block to zoom in.</div>
    </div>
    <div class="spacer"></div>
    <select bind:value={ui.space.volumeId}>
      {#each vols as v}<option value={v.id}>{v.label}{v.online ? "" : " (offline)"} — {bytes(v.indexed_bytes)}</option>{/each}
    </select>
  </div>

  {#if vols.length === 0}
    <div class="card empty"><Icon name="pie" size={30} /><div>Index a drive to see where your space goes.</div></div>
  {:else}
    <div class="card tmcard">
      <div class="crumbs">
        {#each listing?.crumbs ?? [] as c, i}
          {#if i > 0}<Icon name="chevronRight" size={13} class="faint" />{/if}
          <button class="crumb" class:last={i === (listing?.crumbs.length ?? 0) - 1} onclick={() => (dirId = c.id)}>{c.name}</button>
        {/each}
        <div class="spacer"></div>
        {#if listing}
          <span class="muted small">{bytes(listing.dir.size)} · {count(listing.dir.file_count)} files</span>
          <button class="btn sm ghost" onclick={() => browseTo(listing!.dir.id)}><Icon name="list" size={14} /> Open in Browse</button>
        {/if}
      </div>
      <div class="tmbox">
        {#if nodes.length}
          <Treemap {nodes} onopen={(n) => n.id !== null && (dirId = n.id)} />
        {:else}
          <div class="empty">This folder is empty.</div>
        {/if}
      </div>
    </div>

    {#if hist.length >= 2}
      {@const first = hist[0]}
      {@const last = hist[hist.length - 1]}
      {@const delta = last.indexed_bytes - first.indexed_bytes}
      <div class="card growcard">
        <div class="gh">
          <h2>Growth</h2>
          <span class="muted small">
            {delta >= 0 ? "+" : "−"}{bytes(Math.abs(delta))} since {date(first.ts)} ·
            {(last.files - first.files >= 0 ? "+" : "−") + Math.abs(last.files - first.files).toLocaleString()} files
          </span>
        </div>
        <div class="chart" bind:clientWidth={chartW}>
          <Sparkline points={hist.map((p) => ({ ts: p.ts, v: p.indexed_bytes }))} width={chartW} height={110} axes />
        </div>
        <div class="axis faint small"><span>{date(first.ts)}</span><span>{date(last.ts)}</span></div>
      </div>
    {/if}

    {#if cats.length}
      <div class="card catcard">
        <div class="stack">
          {#each cats as c}
            <span style="width:{(c.bytes / catTotal) * 100}%;background:{CATEGORY_COLORS[c.name]}" title="{c.name}: {bytes(c.bytes)}"></span>
          {/each}
        </div>
        <div class="cats">
          {#each cats as c}
            <div class="cat">
              <span class="sw" style="background:{CATEGORY_COLORS[c.name]}"></span>
              <span class="cn ellipsis">{c.name}</span>
              <b class="num">{bytes(c.bytes)}</b>
              <span class="faint num">{plural(c.files, "item")}</span>
              {#if c.wasted > 0}<span class="badge accent" title="Duplicates in this category">{bytes(c.wasted)} dup</span>{/if}
            </div>
          {/each}
        </div>
      </div>
    {/if}

    <div class="card lcard">
      <div class="seg">
        {#each LISTS as l}
          <button class:on={ui.space.list === l.key} onclick={() => { ui.space.list = l.key; selected.clear(); }}>{l.label}</button>
        {/each}
      </div>
      <div class="items">
        {#if loadingList && !items.length}
          {#each [1, 2, 3, 4] as _}<div class="skeleton" style="height:48px;margin:4px 0"></div>{/each}
        {:else if !items.length}
          <div class="empty">Nothing here — nice and tidy.</div>
        {:else}
          {#each items as it (it.kind + it.id)}
            <ItemRow item={it} {maxSize} checkbox checked={selected.has(key(it))} onselect={(on) => pick(it, on)} />
          {/each}
        {/if}
      </div>
    </div>
  {/if}
</div>

<SelectBar {selected} />

<style>
  .small {
    font-size: 12.5px;
  }
  .tmcard {
    padding: 14px;
    margin-bottom: 16px;
  }
  .crumbs {
    display: flex;
    align-items: center;
    gap: 4px;
    margin-bottom: 12px;
    min-height: 28px;
    flex-wrap: wrap;
  }
  .crumb {
    padding: 3px 7px;
    border-radius: 7px;
    color: var(--muted);
    font-weight: 550;
  }
  .crumb:hover {
    background: var(--bg-sunk);
    color: var(--text);
  }
  .crumb.last {
    color: var(--text);
    font-weight: 650;
  }
  .tmbox {
    height: 440px;
  }
  .growcard {
    padding: 16px 18px;
    margin-bottom: 16px;
  }
  .gh {
    display: flex;
    align-items: baseline;
    gap: 12px;
    margin-bottom: 10px;
  }
  .chart {
    width: 100%;
  }
  .axis {
    display: flex;
    justify-content: space-between;
    margin-top: 4px;
  }
  .catcard {
    padding: 16px 18px;
    margin-bottom: 16px;
  }
  .stack {
    display: flex;
    height: 14px;
    border-radius: 99px;
    overflow: hidden;
    gap: 2px;
    margin-bottom: 14px;
  }
  .stack span {
    min-width: 3px;
  }
  .cats {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(300px, 1fr));
    gap: 8px 22px;
  }
  .cat {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 13px;
    white-space: nowrap;
    min-width: 0;
  }
  .cn {
    min-width: 0;
  }
  .sw {
    width: 10px;
    height: 10px;
    border-radius: 3px;
    flex: none;
  }
  .lcard {
    padding: 14px;
  }
  .items {
    margin-top: 10px;
    padding-bottom: 70px;
  }
</style>