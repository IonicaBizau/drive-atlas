<script lang="ts">
  import { open } from "@tauri-apps/plugin-dialog";
  import { api, type MountedVolume, type VolumeStat } from "../lib/api";
  import { ago, bytes, count } from "../lib/format";
  import { ask, browseTo, refresh, toast, ui } from "../lib/state.svelte";
  import { runJob } from "../lib/state.svelte";
  import Icon from "../components/Icon.svelte";
  import Sparkline from "../components/Sparkline.svelte";
  import type { HistoryPoint } from "../lib/api";

  let mounted = $state<MountedVolume[]>([]);
  let indexed = $state<VolumeStat[]>([]);
  let picked = $state<Record<string, boolean>>({});
  let hist = $state<Map<number, HistoryPoint[]>>(new Map());

  $effect(() => {
    ui.version;
    api.mountedVolumes().then((m) => (mounted = m));
    api.summary().then((o) => (indexed = o.volumes));
    api.history(null).then((h) => {
      const m = new Map<number, HistoryPoint[]>();
      for (const p of h) m.set(p.volume_id, [...(m.get(p.volume_id) ?? []), p]);
      hist = m;
    });
  });

  const pickedRoots = $derived(mounted.filter((m) => picked[m.key]).map((m) => m.mount_point));

  async function scan(roots: string[]) {
    if (!roots.length) return;
    try {
      await runJob("scan", () => api.startScan(roots));
      picked = {};
    } catch (e) {
      toast("error", "Can't start scan", String(e));
    }
  }

  async function rescan(ids: number[]) {
    try {
      await runJob("scan", () => api.startRescan(ids));
    } catch (e) {
      toast("error", "Can't start scan", String(e));
    }
  }

  async function addFolder() {
    const dir = await open({ directory: true, multiple: true, title: "Choose folders to index" });
    if (!dir) return;
    scan(Array.isArray(dir) ? dir : [dir]);
  }

  async function forget(v: VolumeStat) {
    if (!(await ask(`Forget “${v.label}”?`, "Its index entries are removed from DriveAtlas. Nothing on the drive itself is touched.", "Forget drive", true)))
      return;
    await api.forgetVolume(v.id);
    toast("ok", `Forgot ${v.label}`);
    refresh();
  }

  function kindLabel(v: { is_ssd: boolean | null; removable: boolean; fs_type: string }) {
    const t = v.is_ssd === true ? "SSD" : v.is_ssd === false ? "HDD" : "Disk";
    return `${v.removable ? "External " : ""}${t}${v.fs_type ? " · " + v.fs_type : ""}`;
  }
</script>

<div class="page">
  <div class="page-head">
    <div>
      <h1>Drives</h1>
      <div class="sub">Index connected drives or single folders. Each drive is scanned in parallel at full speed.</div>
    </div>
    <div class="spacer"></div>
    <button class="btn" onclick={addFolder} disabled={!!ui.job}><Icon name="plus" size={16} /> Index a folder…</button>
    <button class="btn primary" disabled={!pickedRoots.length || !!ui.job} onclick={() => scan(pickedRoots)}>
      <Icon name="zap" size={16} /> Scan {pickedRoots.length || ""} selected
    </button>
  </div>

  <h2 class="sec">Connected now</h2>
  <div class="grid">
    {#each mounted as m (m.key)}
      {@const used = m.total_bytes ? (m.total_bytes - m.free_bytes) / m.total_bytes : 0}
      {@const iv = indexed.find((v) => v.id === m.indexed_id)}
      <div class="dcard card" class:picked={picked[m.key]}>
        <label class="pick">
          <input type="checkbox" bind:checked={picked[m.key]} />
        </label>
        <div class="dic"><Icon name="drive" size={24} /></div>
        <div class="dinfo">
          <div class="dname ellipsis">{m.label}</div>
          <div class="faint small ellipsis">{m.display_root} · {kindLabel(m)}</div>
          <div class="bar" style="margin:10px 0 6px">
            <span style="width:{used * 100}%;background:{used > 0.9 ? 'var(--danger)' : 'var(--gradient)'}"></span>
          </div>
          <div class="small muted">{bytes(m.total_bytes - m.free_bytes)} used · {bytes(m.free_bytes)} free of {bytes(m.total_bytes)}</div>
          <div class="small" style="margin-top:6px">
            {#if iv}
              <span class="badge accent">Indexed {ago(iv.last_scan)} · {count(iv.indexed_files)} files</span>
            {:else}
              <span class="badge">Not indexed yet</span>
            {/if}
          </div>
        </div>
        <div class="dact">
          {#if iv}<button class="btn sm ghost" disabled={!!ui.job} title="Index the whole drive" onclick={() => scan([m.mount_point])}>Whole drive</button>{/if}
          <button class="btn sm {iv ? '' : 'primary'}" disabled={!!ui.job} onclick={() => (iv ? rescan([iv.id]) : scan([m.mount_point]))}>
            <Icon name={iv ? "refresh" : "zap"} size={14} />{iv ? "Rescan" : "Index"}
          </button>
          {#if iv}<button class="btn sm ghost" onclick={() => browseTo(null, iv.id)}>Browse</button>{/if}
        </div>
      </div>
    {/each}
  </div>

  <h2 class="sec">All indexed drives & folders</h2>
  {#if indexed.length === 0}
    <div class="card empty">
      <Icon name="drive" size={30} />
      <div>Nothing indexed yet. Pick a drive above to start.</div>
    </div>
  {:else}
    <div class="card list">
      {#each indexed as v (v.id)}
        <div class="irow">
          <span class="badge {v.online ? 'ok' : 'off'}" style="width:96px;justify-content:center">
            <Icon name={v.online ? "plug" : "unplug"} size={13} />{v.online ? "connected" : "offline"}
          </span>
          <div class="iname">
            <div class="ellipsis" style="font-weight:600">{v.label}</div>
            <div class="faint small ellipsis">{count(v.indexed_files)} files · {v.online ? v.display_root : v.key.startsWith("path:") ? v.mount_point : "last seen at " + v.mount_point}</div>
          </div>
          <div class="growth" title="Indexed size over time">
            {#if (hist.get(v.id) ?? []).length >= 2}
              {@const hp = hist.get(v.id) ?? []}
              {@const delta = hp[hp.length - 1].indexed_bytes - hp[0].indexed_bytes}
              <Sparkline points={hp.map((p) => ({ ts: p.ts, v: p.indexed_bytes }))} width={90} height={26} />
              <span class="small {delta > 0 ? 'up' : delta < 0 ? 'down' : 'faint'}">{delta >= 0 ? "+" : "−"}{bytes(Math.abs(delta))}</span>
            {/if}
          </div>
          <div class="ist num">{bytes(v.indexed_bytes)}</div>
          <div class="ist muted">{ago(v.last_scan)}</div>
          <div class="iact">
            <button class="btn sm ghost" onclick={() => browseTo(null, v.id)}><Icon name="folderOpen" size={14} /> Browse</button>
            <button class="btn sm ghost" disabled={!v.online || !!ui.job} onclick={() => rescan([v.id])}><Icon name="refresh" size={14} /> Rescan</button>
            <button class="icon-btn danger" title="Forget this drive" onclick={() => forget(v)}><Icon name="trash" size={15} /></button>
          </div>
        </div>
      {/each}
    </div>
    <p class="faint small tip">
      <Icon name="info" size={13} /> Offline drives stay fully searchable and browsable. Rescanning only writes what changed, and keeps cached hashes for unchanged files.
    </p>
  {/if}
</div>

<style>
  .small {
    font-size: 12px;
  }
  .sec {
    margin: 8px 0 12px;
  }
  .grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(330px, 1fr));
    gap: 14px;
    margin-bottom: 30px;
  }
  .dcard {
    position: relative;
    display: flex;
    flex-wrap: wrap;
    gap: 14px;
    padding: 16px;
    transition: border-color 0.15s, box-shadow 0.15s;
  }
  .dcard.picked {
    border-color: var(--accent);
    box-shadow: 0 0 0 3px var(--accent-soft);
  }
  .pick {
    position: absolute;
    top: 12px;
    right: 12px;
  }
  .dic {
    width: 46px;
    height: 46px;
    border-radius: 12px;
    display: grid;
    place-items: center;
    background: var(--accent-soft);
    color: var(--accent);
    flex: none;
  }
  .dinfo {
    flex: 1;
    min-width: 0;
    padding-right: 20px;
  }
  .dname {
    font-weight: 650;
    font-size: 15px;
  }
  .dact {
    flex-basis: 100%;
    display: flex;
    justify-content: flex-end;
    gap: 4px;
    padding-top: 10px;
    border-top: 1px solid var(--border);
  }
  .list {
    padding: 6px;
  }
  .irow {
    display: flex;
    align-items: center;
    gap: 14px;
    padding: 10px 12px;
    border-radius: 10px;
  }
  .irow:hover {
    background: var(--bg-sunk);
  }
  .iname {
    flex: 1;
    min-width: 160px;
  }
  .ist {
    width: 100px;
    text-align: right;
    font-size: 13px;
  }
  .growth {
    width: 160px;
    display: flex;
    align-items: center;
    gap: 8px;
    justify-content: flex-end;
  }
  .up {
    color: var(--warn);
    font-weight: 600;
  }
  .down {
    color: var(--ok);
    font-weight: 600;
  }
  .iact {
    display: flex;
    gap: 2px;
    align-items: center;
  }
  .tip {
    display: flex;
    align-items: center;
    gap: 6px;
    margin-top: 12px;
  }
</style>
