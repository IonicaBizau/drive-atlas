<script lang="ts">
  import { api, type DirListing, type VolumeStat } from "../lib/api";
  import { ago, bytes, count } from "../lib/format";
  import { browseTo, toast, ui } from "../lib/state.svelte";
  import ItemRow from "../components/ItemRow.svelte";
  import Icon from "../components/Icon.svelte";

  let vols = $state<VolumeStat[]>([]);
  let listing = $state<DirListing | null>(null);
  let filter = $state("");
  let sortBy = $state<"size" | "name" | "date">("size");
  const cmp = (a: { size: number; name: string; mtime: number }, b: { size: number; name: string; mtime: number }) =>
    sortBy === "name"
      ? a.name.localeCompare(b.name, undefined, { numeric: true, sensitivity: "base" })
      : sortBy === "date"
        ? b.mtime - a.mtime
        : b.size - a.size;

  $effect(() => {
    ui.version;
    api.summary().then((o) => (vols = o.volumes));
  });

  $effect(() => {
    const { dirId, volumeId } = ui.browse;
    ui.version;
    if (dirId === null && volumeId === null) {
      listing = null;
      return;
    }
    let stale = false;
    api.listDir(dirId, volumeId)
      .then((l) => {
        if (stale) return;
        listing = l;
        filter = "";
      })
      .catch((e) => {
        toast("error", "Couldn't open folder", String(e));
        if (!stale) ui.browse = { dirId: null, volumeId: null };
      });
    return () => (stale = true);
  });

  const vol = $derived(listing ? vols.find((v) => v.id === listing!.dir.volume_id) : null);
  const f = $derived(filter.toLowerCase());
  const dirs = $derived((listing?.dirs ?? []).filter((d) => !f || d.name.toLowerCase().includes(f)).sort(cmp));
  const files = $derived((listing?.files ?? []).filter((d) => !f || d.name.toLowerCase().includes(f)).sort(cmp));
  const maxSize = $derived(Math.max(1, ...dirs.map((d) => d.size), ...files.map((d) => d.size)));
</script>

<div class="page">
  {#if !listing}
    <div class="page-head">
      <div>
        <h1>Browse</h1>
        <div class="sub">Explore any indexed drive, connected or not.</div>
      </div>
    </div>
    <div class="vgrid">
      {#each vols as v (v.id)}
        <button class="vcard card" onclick={() => browseTo(null, v.id)}>
          <div class="vic" class:off={!v.online}><Icon name="drive" size={26} /></div>
          <div class="vn ellipsis">{v.label}</div>
          <div class="faint small">{bytes(v.indexed_bytes)} · {count(v.indexed_files)} files</div>
          <span class="badge {v.online ? 'ok' : 'off'}"><span class="dot"></span>{v.online ? "connected" : `offline · seen ${ago(v.last_seen)}`}</span>
        </button>
      {/each}
      {#if !vols.length}
        <div class="card empty" style="grid-column:1/-1"><Icon name="folder" size={30} /><div>Index a drive first.</div></div>
      {/if}
    </div>
  {:else}
    <div class="page-head">
      <button class="icon-btn" title="All drives" onclick={() => (ui.browse = { dirId: null, volumeId: null })}><Icon name="grid" size={18} /></button>
      <div class="crumbs">
        {#each listing.crumbs as c, i}
          {#if i > 0}<Icon name="chevronRight" size={14} class="faint" />{/if}
          <button class="crumb" class:last={i === listing.crumbs.length - 1} onclick={() => browseTo(c.id)}>{c.name}</button>
        {/each}
      </div>
      <div class="spacer"></div>
      {#if vol && !vol.online}
        <span class="badge off" title="You can browse and search it; connect it to open or remove files"><Icon name="unplug" size={13} /> Offline — read-only</span>
      {/if}
      <div class="seg">
        <button class:on={sortBy === "size"} onclick={() => (sortBy = "size")}>Size</button>
        <button class:on={sortBy === "name"} onclick={() => (sortBy = "name")}>Name</button>
        <button class:on={sortBy === "date"} onclick={() => (sortBy = "date")}>Date</button>
      </div>
      <input type="search" placeholder="Filter this folder…" bind:value={filter} style="width:200px" />
    </div>

    <div class="summary muted">
      {bytes(listing.dir.size)} · {count(listing.dir.file_count)} files in total
      {#if listing.dir.is_dupe}<span class="badge accent">this folder has an identical copy</span>{/if}
    </div>

    <div class="card list">
      {#if listing.crumbs.length > 1}
        <button class="up" onclick={() => browseTo(listing!.crumbs[listing!.crumbs.length - 2].id)}>
          <Icon name="arrowUp" size={15} /> Up to {listing.crumbs[listing.crumbs.length - 2].name}
        </button>
      {/if}
      {#each dirs as d (d.kind + d.id)}
        <ItemRow item={d} {maxSize} showDrive={false} showPath={false} />
      {/each}
      {#each files as fi (fi.kind + fi.id)}
        <ItemRow item={fi} {maxSize} showDrive={false} showPath={false} />
      {/each}
      {#if listing.files_total > listing.files.length}
        <div class="faint more">Showing the {count(listing.files.length)} largest of {count(listing.files_total)} files.</div>
      {/if}
      {#if !dirs.length && !files.length}
        <div class="empty">{filter ? "No matches." : "Empty folder."}</div>
      {/if}
    </div>
  {/if}
</div>

<style>
  .small {
    font-size: 12.5px;
  }
  .vgrid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(220px, 1fr));
    gap: 14px;
  }
  .vcard {
    display: grid;
    justify-items: center;
    gap: 6px;
    padding: 22px 16px;
    text-align: center;
    transition: border-color 0.15s, transform 0.15s;
  }
  .vcard:hover {
    border-color: var(--accent);
    transform: translateY(-2px);
  }
  .vic {
    width: 56px;
    height: 56px;
    border-radius: 16px;
    display: grid;
    place-items: center;
    background: var(--gradient);
    color: white;
    margin-bottom: 6px;
  }
  .vic.off {
    background: var(--bg-sunk);
    color: var(--muted);
  }
  .vn {
    font-weight: 650;
    max-width: 100%;
  }
  .crumbs {
    display: flex;
    align-items: center;
    gap: 2px;
    flex-wrap: wrap;
    min-width: 0;
  }
  .crumb {
    padding: 4px 8px;
    border-radius: 8px;
    color: var(--muted);
    font-weight: 550;
    font-size: 15px;
  }
  .crumb:hover {
    background: var(--bg-sunk);
    color: var(--text);
  }
  .crumb.last {
    color: var(--text);
    font-weight: 700;
    font-size: 20px;
  }
  .summary {
    display: flex;
    align-items: center;
    gap: 10px;
    margin: -10px 0 14px 46px;
    font-size: 13px;
  }
  .list {
    padding: 6px;
  }
  .up {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 9px 12px;
    color: var(--muted);
    width: 100%;
    border-radius: 10px;
    font-weight: 550;
  }
  .up:hover {
    background: var(--bg-sunk);
  }
  .more {
    padding: 12px;
    text-align: center;
    font-size: 12.5px;
  }
</style>
