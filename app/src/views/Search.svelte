<script lang="ts">
  import { api, CATEGORIES, type SearchResult, type VolumeStat } from "../lib/api";
  import { count, debounce } from "../lib/format";
  import { toast, ui } from "../lib/state.svelte";
  import ItemRow from "../components/ItemRow.svelte";
  import { exportCsv } from "../lib/actions";
  import Icon from "../components/Icon.svelte";

  let vols = $state<VolumeStat[]>([]);
  let res = $state<SearchResult | null>(null);
  let volumeId = $state<number | null>(null);
  let online = $state<boolean | null>(null);
  let category = $state<string | null>(null);
  let onlyDupes = $state(false);
  let minSize = $state<number | null>(null);
  let sort = $state("relevance");
  let busy = $state(false);


  $effect(() => {
    ui.version;
    api.summary().then((o) => (vols = o.volumes));
  });

  // Packages (Logic projects, photo libraries…) are shown with files.
  const dirs = $derived((res?.dirs ?? []).filter((d) => !d.is_pkg));
  const files = $derived([...(res?.dirs ?? []).filter((d) => d.is_pkg), ...(res?.files ?? [])]);

  const hasFilter = $derived(volumeId !== null || online !== null || category !== null || onlyDupes || minSize !== null);

  const lastQuery = () => ({
    q: ui.searchQuery.trim(),
    volume_ids: volumeId === null ? [] : [volumeId],
    online,
    category,
    only_dupes: onlyDupes,
    min_size: minSize,
    sort,
    limit: 100000,
  });

  let seq = 0;
  async function run() {
    const my = ++seq;
    const q = ui.searchQuery.trim();
    if (!q && !hasFilter) {
      res = null;
      return;
    }
    busy = true;
    try {
      const r = await api.search({
        q,
        volume_ids: volumeId === null ? [] : [volumeId],
        online,
        category,
        only_dupes: onlyDupes,
        min_size: minSize,
        sort: !q && sort === "relevance" ? "size" : sort,
        limit: 300,
      });
      if (my === seq) res = r;
    } catch (e) {
      if (my === seq) toast("error", "Search failed", String(e));
    } finally {
      if (my === seq) busy = false;
    }
  }
  const runDebounced = debounce(run, 120);

  $effect(() => {
    volumeId;
    online;
    category;
    onlyDupes;
    minSize;
    sort;
    ui.version;
    run();
  });
</script>

<div class="page">
  <div class="sbox card">
    <Icon name="search" size={22} />
    <!-- svelte-ignore a11y_autofocus -->
    <input
      id="search-input"
      type="text"
      placeholder="Search every file and folder on all your drives…"
      bind:value={ui.searchQuery}
      oninput={runDebounced}
      autofocus
      spellcheck="false"
      autocomplete="off"
    />
    {#if busy}<span class="faint small">searching…</span>{:else if res}<span class="faint small">{res.elapsed_ms} ms</span>{/if}
  </div>

  <div class="filters">
    <select bind:value={volumeId}>
      <option value={null}>All drives</option>
      {#each vols as v}<option value={v.id}>{v.label}</option>{/each}
    </select>
    <div class="seg">
      <button class:on={online === null} onclick={() => (online = null)}>Any</button>
      <button class:on={online === true} onclick={() => (online = true)}><Icon name="plug" size={13} /> Connected</button>
      <button class:on={online === false} onclick={() => (online = false)}><Icon name="unplug" size={13} /> Offline</button>
    </div>
    <select bind:value={category}>
      <option value={null}>Any type</option>
      {#each CATEGORIES as c}<option value={c}>{c}</option>{/each}
    </select>
    <select bind:value={minSize}>
      <option value={null}>Any size</option>
      <option value={1_000_000}>≥ 1 MB</option>
      <option value={100_000_000}>≥ 100 MB</option>
      <option value={1_000_000_000}>≥ 1 GB</option>
    </select>
    <label class="chk"><input type="checkbox" bind:checked={onlyDupes} /> Only duplicates</label>
    <div class="spacer"></div>
    {#if res && (res.dirs.length || res.files.length)}
      <button class="btn" title="Export all matches as CSV" onclick={() => exportCsv("search.csv", "item", (p) => api.exportSearch(lastQuery(), p))}>
        <Icon name="export" size={15} /> CSV
      </button>
    {/if}
    <select bind:value={sort}>
      <option value="relevance">Best match</option>
      <option value="size">Largest</option>
      <option value="newest">Newest</option>
      <option value="oldest">Oldest</option>
      <option value="name">Name</option>
    </select>
  </div>

  {#if !res}
    <div class="hint">
      <div class="hic"><Icon name="search" size={30} /></div>
      <h2>Find anything, on any drive</h2>
      <p class="muted">
        Type part of a name — <span class="kbd">vacation 2019</span>, <span class="kbd">.psd</span>, <span class="kbd">invoice</span>.
        Results include drives that aren't plugged in, so you know exactly which disk to grab.
      </p>
    </div>
  {:else if !dirs.length && !files.length}
    <div class="card empty"><Icon name="search" size={28} /><div>No matches.</div></div>
  {:else}
    {#if dirs.length}
      <h3 class="sec">Folders <span class="faint">{count(dirs.length)}</span></h3>
      <div class="card list">
        {#each dirs as d (d.id)}<ItemRow item={d} canTrash={false} />{/each}
      </div>
    {/if}
    {#if files.length}
      <h3 class="sec">Files <span class="faint">{count(files.length)}{res.files.length >= 300 ? "+" : ""}</span></h3>
      <div class="card list">
        {#each files as f (f.kind + f.id)}<ItemRow item={f} />{/each}
      </div>
    {/if}
  {/if}
</div>

<style>
  .small {
    font-size: 12px;
  }
  .sbox {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 0 18px;
    height: 58px;
    color: var(--muted);
    margin-bottom: 12px;
  }
  .sbox input {
    flex: 1;
    border: none;
    box-shadow: none;
    background: transparent;
    font-size: 18px;
    height: 100%;
    padding: 0;
  }
  .filters {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
    margin-bottom: 20px;
  }
  .chk {
    display: flex;
    align-items: center;
    gap: 7px;
    font-size: 13px;
    color: var(--text-2);
    padding: 0 6px;
  }
  .sec {
    margin: 4px 4px 10px;
    display: flex;
    gap: 8px;
  }
  .list {
    padding: 6px;
    margin-bottom: 22px;
  }
  .hint {
    text-align: center;
    padding: 70px 20px;
  }
  .hic {
    width: 64px;
    height: 64px;
    margin: 0 auto 16px;
    border-radius: 20px;
    display: grid;
    place-items: center;
    background: var(--accent-soft);
    color: var(--accent);
  }
  .hint p {
    max-width: 520px;
    margin: 10px auto 0;
    line-height: 1.6;
  }
  .kbd {
    font-family: var(--mono);
    font-size: 12.5px;
    background: var(--bg-sunk);
    border: 1px solid var(--border);
    padding: 1px 6px;
    border-radius: 6px;
    color: var(--text-2);
  }
</style>
