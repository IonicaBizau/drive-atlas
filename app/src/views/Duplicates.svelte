<script lang="ts">
  import { SvelteMap } from "svelte/reactivity";
  import { api, CATEGORIES, type Group, type Item, type Summary } from "../lib/api";
  import { bytes, count, debounce, plural } from "../lib/format";
  import { toast, ui } from "../lib/state.svelte";
  import { runJob } from "../lib/state.svelte";
  import { exportCsv, trashItems } from "../lib/actions";
  import GroupCard from "../components/GroupCard.svelte";
  import SimilarCard from "../components/SimilarCard.svelte";
  import type { SimilarPair } from "../lib/api";
  import Icon from "../components/Icon.svelte";

  const PAGE = 40;
  let groups = $state<Group[]>([]);
  let ov = $state<Summary | null>(null);
  let loading = $state(false);
  let done = $state(false);
  let q = $state("");
  let sort = $state("wasted");
  let minSize = $state<number | null>(null);
  const selected = new SvelteMap<string, Item>();
  let expandAll = $state(false);

  let similar = $state<SimilarPair[]>([]);
  let simMin = $state(0.6);

  const query = () => ({
    kind: ui.dupes.kind === "similar" ? null : ui.dupes.kind,
    category: ui.dupes.category,
    volume_id: ui.dupes.volumeId,
    scope: ui.dupes.scope,
    min_size: minSize,
    q: q || null,
    sort,
  });

  let seq = 0;
  /** Latest request wins: switching tabs/filters never leaves stale data or spinners. */
  async function load(reset: boolean) {
    if (!reset && (loading || done)) return;
    const my = ++seq;
    loading = true;
    try {
      if (ui.dupes.kind === "similar") {
        const r = await api.similarFolders(simMin);
        if (my !== seq) return;
        similar = r;
        done = true;
      } else {
        const page = await api.groups({ ...query(), limit: PAGE, offset: reset ? 0 : groups.length });
        if (my !== seq) return;
        groups = reset ? page : [...groups, ...page];
        done = page.length < PAGE;
      }
    } catch (e) {
      if (my === seq) toast("error", "Couldn't load duplicates", String(e));
    } finally {
      if (my === seq) loading = false;
    }
  }

  $effect(() => {
    ui.version;
    ui.dupes.kind;
    ui.dupes.category;
    ui.dupes.volumeId;
    ui.dupes.scope;
    sort;
    minSize;
    simMin;
    load(true);
    api.summary().then((o) => (ov = o));
  });
  const reloadDebounced = debounce(() => load(true), 200);

  let sentinel = $state<HTMLElement>();
  $effect(() => {
    if (!sentinel) return;
    const io = new IntersectionObserver((e) => {
      if (e[0].isIntersecting && !done && !loading) load(false);
    });
    io.observe(sentinel);
    return () => io.disconnect();
  });

  const selBytes = $derived([...selected.values()].reduce((a, i) => a + i.size, 0));

  type Rule = "newest" | "oldest" | "shortest" | "longest" | "volume" | "per-drive";
  let keepVolume = $state<number | null>(null);

  /** Select every copy except one to keep, per loaded group. */
  function smartSelect(rule: Rule) {
    selected.clear();
    if (rule === "per-drive") {
      // Keep backups: one copy per drive stays, extra copies on the same drive go.
      for (const g of groups) {
        const byVol = new Map<number, Item[]>();
        for (const e of g.entries) if (!e.covered) byVol.set(e.volume_id, [...(byVol.get(e.volume_id) ?? []), e]);
        for (const list of byVol.values()) {
          if (list.length < 2) continue;
          const sorted = [...list].sort((a, b) => a.rel_path.length - b.rel_path.length);
          for (const e of sorted.slice(1)) if (e.online) selected.set(`${e.kind}:${e.id}`, e);
        }
      }
      expandAll = true;
      if (!selected.size) toast("info", "Nothing to select", "No drive holds more than one copy of anything loaded here.");
      return;
    }
    for (const g of groups) {
      const cands = g.entries.filter((e) => !e.covered);
      if (cands.length < 2 && !g.entries.some((e) => e.covered)) continue;
      let keep: Item | undefined;
      const sorted = [...cands];
      if (rule === "newest") sorted.sort((a, b) => b.mtime - a.mtime);
      if (rule === "oldest") sorted.sort((a, b) => a.mtime - b.mtime);
      if (rule === "shortest") sorted.sort((a, b) => a.rel_path.length - b.rel_path.length);
      if (rule === "longest") sorted.sort((a, b) => b.rel_path.length - a.rel_path.length);
      if (rule === "volume") {
        keep = sorted.find((e) => e.volume_id === keepVolume);
        if (!keep) continue; // no copy on that drive: leave the group alone
      }
      // If some copy lives inside a duplicate folder, that one is kept implicitly.
      const covered = g.entries.some((e) => e.covered);
      keep = keep ?? (covered ? undefined : sorted[0]);
      for (const e of cands) if (e !== keep && e.online) selected.set(`${e.kind}:${e.id}`, e);
    }
    expandAll = true;
    if (!selected.size) toast("info", "Nothing to select", "No removable copies match that rule on connected drives.");
  }

  async function trashSelected() {
    if (await trashItems([...selected.values()])) selected.clear();
  }

  async function findDupes() {
    try {
      await runJob("dupes", () => api.startDupes());
    } catch (e) {
      toast("error", "Can't start", String(e));
    }
  }
</script>

<div class="page">
  <div class="page-head">
    <div>
      <h1>Duplicates</h1>
      <div class="sub">
        {#if ov}
          {bytes(ov.wasted_bytes)} reclaimable · {plural(ov.dir_groups, "duplicate folder")} · {plural(ov.file_groups, "duplicate file set")}
        {/if}
      </div>
    </div>
    <div class="spacer"></div>
    <button class="btn" title="Export every duplicate set as CSV" onclick={() => exportCsv("duplicates.csv", "duplicate set", (p) => api.exportDupes(query(), p))}>
      <Icon name="export" size={16} /> Export CSV
    </button>
    <button class="btn" disabled={!!ui.job} onclick={findDupes}><Icon name="refresh" size={16} /> Check again</button>
  </div>

  <div class="toolbar card">
    <div class="seg">
      <button class:on={ui.dupes.kind === null} onclick={() => (ui.dupes.kind = null)}>All</button>
      <button class:on={ui.dupes.kind === "dir"} onclick={() => (ui.dupes.kind = "dir")}><Icon name="folder" size={14} /> Folders</button>
      <button class:on={ui.dupes.kind === "file"} onclick={() => (ui.dupes.kind = "file")}><Icon name="file" size={14} /> Files</button>
      <button class:on={ui.dupes.kind === "similar"} onclick={() => (ui.dupes.kind = "similar")} title="Folders that are mostly — but not exactly — the same">
        <Icon name="layers" size={14} /> Similar
      </button>
    </div>
    {#if ui.dupes.kind === "similar"}
      <span class="muted" style="font-size:13px">At least</span>
      <select bind:value={simMin}>
        <option value={0.5}>50% in common</option>
        <option value={0.6}>60% in common</option>
        <option value={0.8}>80% in common</option>
        <option value={0.9}>90% in common</option>
      </select>
      <div class="spacer"></div>
    {:else}
    <input type="search" placeholder="Filter by name…" bind:value={q} oninput={reloadDebounced} style="width:180px" />
    <select bind:value={ui.dupes.scope} title="Copies on the same drive are real waste; copies on different drives are often backups">
      <option value={null}>Anywhere</option>
      <option value="same">Same drive</option>
      <option value="across">Across drives (backups)</option>
    </select>
    <select bind:value={ui.dupes.volumeId}>
      <option value={null}>All drives</option>
      {#each ov?.volumes ?? [] as v}<option value={v.id}>{v.label}</option>{/each}
    </select>
    <select bind:value={ui.dupes.category}>
      <option value={null}>All types</option>
      {#each CATEGORIES as c}<option value={c}>{c}</option>{/each}
    </select>
    <select bind:value={minSize}>
      <option value={null}>Any size</option>
      <option value={1_000_000}>≥ 1 MB</option>
      <option value={10_000_000}>≥ 10 MB</option>
      <option value={100_000_000}>≥ 100 MB</option>
      <option value={1_000_000_000}>≥ 1 GB</option>
    </select>
    <div class="spacer"></div>
    <select bind:value={sort}>
      <option value="wasted">Most space</option>
      <option value="size">Largest item</option>
      <option value="copies">Most copies</option>
      <option value="name">Name</option>
    </select>
    {/if}
  </div>

  {#if ui.dupes.kind === "similar"}
    <p class="muted simhint">
      <Icon name="info" size={14} /> Near-copies, like an outdated backup next to the original. Nothing is selected for removal here —
      browse both, copy over what's unique, then delete the one you don't need.
    </p>
    {#if !loading && similar.length === 0}
      <div class="card empty"><Icon name="layers" size={30} /><h2>No similar folders</h2><div>Try a lower threshold.</div></div>
    {:else}
      <div class="list">
        {#each similar as p, i (p.a.id + ":" + p.b.id)}<SimilarCard pair={p} initiallyOpen={i === 0} />{/each}
        {#if loading}{#each [1, 2, 3] as _}<div class="skeleton" style="height:120px"></div>{/each}{/if}
      </div>
    {/if}
  {:else}
  <div class="smart">
    <Icon name="sparkles" size={15} />
    <span class="muted">Smart select — keep one copy and select the rest:</span>
    <button class="btn sm" onclick={() => smartSelect("newest")}>Keep newest</button>
    <button class="btn sm" onclick={() => smartSelect("oldest")}>Keep oldest</button>
    <button class="btn sm" onclick={() => smartSelect("shortest")}>Keep shortest path</button>
    <button class="btn sm" title="Keep one copy on each drive (backups stay), remove extra copies within a drive" onclick={() => smartSelect("per-drive")}>Keep one per drive</button>
    <select class="sm" bind:value={keepVolume} onchange={() => keepVolume !== null && smartSelect("volume")}>
      <option value={null}>Keep the copy on…</option>
      {#each ov?.volumes ?? [] as v}<option value={v.id}>{v.label}</option>{/each}
    </select>
  </div>

  {#if !loading && groups.length === 0}
    <div class="card empty">
      <Icon name="check" size={30} />
      <h2>No duplicates here</h2>
      <div>Try other filters, or run a duplicate check after indexing more drives.</div>
    </div>
  {:else}
    <div class="list">
      {#each groups as g, i (g.kind + g.hash)}
        <GroupCard group={g} {selected} open={expandAll || i === 0} />
      {/each}
      {#if loading}
        {#each [1, 2, 3] as _}<div class="skeleton" style="height:66px"></div>{/each}
      {/if}
      <div bind:this={sentinel} style="height:1px"></div>
    </div>
  {/if}
  {/if}
</div>

<svelte:window onkeydown={(e) => e.key === "Escape" && selected.size && selected.clear()} />

{#if selected.size}
  <div class="footer fade-up">
    <div class="ft card">
      <div>
        <div style="font-weight:650">{count(selected.size)} selected</div>
        <div class="muted" style="font-size:12.5px">{bytes(selBytes)} will be freed · Esc to clear</div>
      </div>
      <div class="spacer"></div>
      <button class="btn" onclick={() => selected.clear()}>Clear</button>
      <button class="btn danger" onclick={trashSelected}><Icon name="trash" size={15} /> Move to Trash</button>
    </div>
  </div>
{/if}

<style>
  .toolbar {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 10px;
    margin-bottom: 12px;
    flex-wrap: wrap;
  }
  .smart {
    display: flex;
    align-items: center;
    gap: 8px;
    margin: 0 4px 16px;
    font-size: 13px;
    flex-wrap: wrap;
    color: var(--accent-text);
  }
  select.sm {
    height: 28px;
    font-size: 13px;
    border-radius: 8px;
  }
  .simhint {
    display: flex;
    align-items: center;
    gap: 7px;
    margin: 0 4px 14px;
    font-size: 13px;
  }
  .list {
    display: grid;
    gap: 10px;
    padding-bottom: 90px;
  }
  .footer {
    position: fixed;
    left: 236px;
    right: 0;
    bottom: 18px;
    display: flex;
    justify-content: center;
    pointer-events: none;
    z-index: 20;
  }
  .ft {
    pointer-events: auto;
    display: flex;
    align-items: center;
    gap: 10px;
    width: min(720px, calc(100% - 64px));
    padding: 12px 14px 12px 20px;
    box-shadow: var(--shadow-lg);
  }
</style>
