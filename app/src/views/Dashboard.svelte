<script lang="ts">
  import { SvelteMap } from "svelte/reactivity";
  import { api, type Item, type MountedVolume, type Overview } from "../lib/api";
  import { ago, bytes, bytesParts, CATEGORY_COLORS, count, plural } from "../lib/format";
  import { browseTo, go, toast, ui } from "../lib/state.svelte";
  import { runJob } from "../lib/state.svelte";
  import Donut from "../components/Donut.svelte";
  import GroupCard from "../components/GroupCard.svelte";
  import Icon from "../components/Icon.svelte";
  import { trashItems } from "../lib/actions";

  let o = $state<Overview | null>(null);
  let mounted = $state<MountedVolume[]>([]);
  let loading = $state(true);
  const selected = new SvelteMap<string, Item>();

  $effect(() => {
    ui.version;
    Promise.all([api.overview(), api.mountedVolumes()])
      .then(([ov, m]) => {
        o = ov;
        mounted = m;
      })
      .catch((e) => toast("error", "Couldn't load overview", String(e)))
      .finally(() => (loading = false));
  });

  const slices = $derived((o?.categories ?? []).map((c) => ({ label: c.name, value: c.bytes, color: CATEGORY_COLORS[c.name] })));
  const hero = $derived(bytesParts(o?.wasted_bytes ?? 0));
  const selBytes = $derived([...selected.values()].reduce((a, i) => a + i.size, 0));

  async function scan(roots: string[]) {
    try {
      await runJob("scan", () => api.startScan(roots));
    } catch (e) {
      toast("error", "Can't start", String(e));
    }
  }

  async function rescanAll() {
    try {
      await runJob("scan", () => api.startRescan(null));
    } catch (e) {
      toast("error", "Can't start", String(e));
    }
  }

  async function findDupes() {
    try {
      await runJob("dupes", () => api.startDupes());
    } catch (e) {
      toast("error", "Can't start", String(e));
    }
  }

  async function trashSelected() {
    if (await trashItems([...selected.values()])) selected.clear();
  }

  function openJunk(key: string) {
    ui.space.list = key;
    go("space");
  }
</script>

<div class="page">
  <div class="page-head">
    <div>
      <h1>Overview</h1>
      <div class="sub">
        {#if o && o.volumes.length}
          {count(o.total_files)} files · {bytes(o.total_bytes)} across {plural(o.volumes.length, "drive")}
        {:else}
          Your catalog of every drive — searchable even when they're unplugged.
        {/if}
      </div>
    </div>
    <div class="spacer"></div>
    {#if o?.volumes.length}
      <button class="btn" disabled={!!ui.job} onclick={findDupes}><Icon name="copy" size={16} /> Find duplicates</button>
      <button class="btn primary" disabled={!!ui.job} onclick={rescanAll}>
        <Icon name="refresh" size={16} /> Rescan connected
      </button>
    {/if}
  </div>

  {#if loading}
    <div class="grid4">
      {#each [1, 2, 3, 4] as _}<div class="skeleton" style="height:96px"></div>{/each}
    </div>
  {:else if o && o.volumes.length === 0}
    <div class="welcome card">
      <img src="/icon.png" alt="" width="72" height="72" />
      <h1>Welcome to DriveAtlas</h1>
      <p class="muted">
        Index your drives once, then search, browse and analyze them any time — even when they're not connected.
        Find duplicate files and whole duplicate folders across drives, and free up space safely.
      </p>
      <div class="vols">
        {#each mounted as m}
          <button class="vol card" onclick={() => scan([m.mount_point])}>
            <Icon name="drive" size={22} />
            <div class="vl">
              <div class="vn">{m.label}</div>
              <div class="faint small">{bytes(m.total_bytes - m.free_bytes)} used · {m.display_root}</div>
            </div>
            <span class="btn sm primary">Index</span>
          </button>
        {/each}
      </div>
      <button class="btn ghost" onclick={() => go("drives")}><Icon name="plus" size={16} /> Choose a folder instead…</button>
    </div>
  {:else if o}
    <div class="top">
      <div class="hero card">
        <div class="hl">
          <div class="eyebrow"><Icon name="sparkles" size={15} /> Space you can free up</div>
          <div class="big"><span class="grad">{hero[0]}</span><span class="unit">{hero[1]}</span></div>
          <div class="muted">
            {bytes(o.wasted_dir_bytes)} in {plural(o.dir_groups, "duplicate folder")} · {bytes(o.wasted_file_bytes)} in
            {plural(o.file_groups, "duplicate file set")}
          </div>
          {#if o.same_drive_bytes > 0 && o.same_drive_bytes < o.wasted_bytes}
            <button class="samedrive" onclick={() => { ui.dupes.scope = "same"; go("duplicates"); }}>
              {bytes(o.same_drive_bytes)} are extra copies on the same drive — the rest are copies across drives (often backups)
            </button>
          {/if}
          {#if o.reclaim_now_bytes < o.wasted_bytes}
            <div class="faint small" style="margin-top:4px">
              {bytes(o.reclaim_now_bytes)} on connected drives — connect the others to clean the rest
            </div>
          {/if}
          <div class="hbtns">
            <button class="btn primary" onclick={() => go("duplicates")}><Icon name="copy" size={16} /> Review duplicates</button>
            <button class="btn" onclick={() => go("space")}><Icon name="pie" size={16} /> Where's my space?</button>
          </div>
        </div>
        <div class="donutwrap">
          <Donut {slices} center={bytes(o.total_bytes)} sub="indexed" size={200} />
          <div class="legend">
            {#each o.categories.slice(0, 8) as c}
              <div class="lg">
                <span class="sw" style="background:{CATEGORY_COLORS[c.name]}"></span>
                <span class="ellipsis">{c.name}</span>
                <span class="faint num">{bytes(c.bytes)}</span>
              </div>
            {/each}
          </div>
        </div>
      </div>
    </div>

    <div class="grid4">
      <div class="stat card"><div class="sl">Files indexed</div><div class="sv num">{count(o.total_files)}</div><div class="faint small">{count(o.total_dirs)} folders</div></div>
      <div class="stat card"><div class="sl">Indexed size</div><div class="sv num">{bytes(o.total_bytes)}</div><div class="faint small">across all drives</div></div>
      <div class="stat card">
        <div class="sl">Drives</div>
        <div class="sv num">{o.volumes.length}</div>
        <div class="faint small">{o.volumes.filter((v) => v.online).length} connected · {o.volumes.filter((v) => !v.online).length} offline</div>
      </div>
      <div class="stat card"><div class="sl">Duplicate sets</div><div class="sv num">{count(o.file_groups + o.dir_groups)}</div><div class="faint small">{count(o.dir_groups)} folders · {count(o.file_groups)} files</div></div>
    </div>

    <div class="cols">
      <section class="card pad">
        <div class="sh">
          <h2>Quick wins</h2>
          <div class="spacer"></div>
          <button class="btn sm ghost" onclick={() => go("duplicates")}>See all <Icon name="chevronRight" size={14} /></button>
        </div>
        {#if o.top_groups.length === 0}
          <div class="empty">
            <Icon name="check" size={28} />
            <div>No duplicates found yet.</div>
            <button class="btn sm" disabled={!!ui.job} onclick={findDupes}>Check for duplicates</button>
          </div>
        {:else}
          <div class="glist">
            {#each o.top_groups as g (g.kind + g.hash)}
              <GroupCard group={g} {selected} />
            {/each}
          </div>
          {#if selected.size}
            <div class="selbar">
              <span><b>{selected.size}</b> selected · {bytes(selBytes)}</span>
              <div class="spacer"></div>
              <button class="btn sm" onclick={() => selected.clear()}>Clear</button>
              <button class="btn sm danger" onclick={trashSelected}><Icon name="trash" size={14} /> Move to Trash</button>
            </div>
          {/if}
        {/if}
      </section>

      <div class="rightcol">
        <section class="card pad">
          <div class="sh"><h2>Drives</h2><div class="spacer"></div><button class="btn sm ghost" onclick={() => go("drives")}>Manage <Icon name="chevronRight" size={14} /></button></div>
          {#each o.volumes as v (v.id)}
            {@const used = v.total_bytes ? (v.total_bytes - v.free_bytes) / v.total_bytes : 0}
            <button class="drive" onclick={() => browseTo(null, v.id)}>
              <div class="dtop">
                <Icon name="drive" size={17} />
                <span class="dn ellipsis">{v.label}</span>
                <span class="badge {v.online ? 'ok' : 'off'}"><span class="dot"></span>{v.online ? "connected" : "offline"}</span>
              </div>
              {#if v.total_bytes}
                <div class="bar">
                  <span style="width:{used * 100}%;background:{used > 0.9 ? 'var(--danger)' : 'var(--gradient)'}"></span>
                </div>
              {/if}
              <div class="dmeta faint">
                <span>{bytes(v.indexed_bytes)} indexed{v.total_bytes ? ` · ${bytes(v.free_bytes)} free of ${bytes(v.total_bytes)}` : ""}</span>
                <span>{ago(v.last_scan)}</span>
              </div>
            </button>
          {/each}
        </section>

        <section class="card pad">
          <div class="sh"><h2>Worth a look</h2></div>
          {#each o.junk as j}
            <button class="junk" onclick={() => openJunk(j.key)} disabled={!j.files}>
              <Icon name={j.key === "installers" ? "disc" : j.key === "archives" ? "archive" : "clock"} size={18} />
              <div class="jt">
                <div>{j.title}</div>
                <div class="faint small">{plural(j.files, "file")}</div>
              </div>
              <span class="num jb">{bytes(j.bytes)}</span>
              <Icon name="chevronRight" size={15} class="faint" />
            </button>
          {/each}
        </section>
      </div>
    </div>
  {/if}
</div>

<style>
  .small {
    font-size: 12px;
  }
  .hero {
    display: flex;
    align-items: center;
    gap: 28px;
    padding: 26px 28px;
    margin-bottom: 16px;
    background:
      radial-gradient(1200px 300px at -10% -40%, rgba(91, 91, 240, 0.12), transparent 60%),
      radial-gradient(800px 300px at 110% 140%, rgba(14, 165, 233, 0.1), transparent 60%),
      var(--bg-elev);
  }
  .hl {
    flex: 1;
    min-width: 0;
  }
  .eyebrow {
    display: inline-flex;
    gap: 6px;
    align-items: center;
    font-weight: 600;
    color: var(--accent-text);
    font-size: 13px;
  }
  .big {
    margin: 6px 0 6px;
    line-height: 1;
  }
  .grad {
    font-size: 64px;
    font-weight: 800;
    letter-spacing: -0.04em;
    background: var(--gradient);
    -webkit-background-clip: text;
    background-clip: text;
    color: transparent;
  }
  .unit {
    font-size: 28px;
    font-weight: 700;
    margin-left: 8px;
    color: var(--text-2);
  }
  .samedrive {
    display: block;
    padding: 0;
    margin-top: 4px;
    font-size: 12.5px;
    color: var(--accent-text);
    text-align: left;
  }
  .samedrive:hover {
    text-decoration: underline;
  }
  .hbtns {
    display: flex;
    gap: 8px;
    margin-top: 18px;
  }
  .donutwrap {
    display: flex;
    align-items: center;
    gap: 18px;
  }
  .legend {
    display: grid;
    gap: 5px;
    width: 210px;
    font-size: 12.5px;
  }
  .lg {
    display: grid;
    grid-template-columns: 10px 1fr auto;
    gap: 8px;
    align-items: center;
  }
  .sw {
    width: 10px;
    height: 10px;
    border-radius: 3px;
  }
  .grid4 {
    display: grid;
    grid-template-columns: repeat(4, 1fr);
    gap: 14px;
    margin-bottom: 16px;
  }
  .stat {
    padding: 16px 18px;
  }
  .sl {
    font-size: 12.5px;
    color: var(--muted);
    font-weight: 550;
  }
  .sv {
    font-size: 26px;
    font-weight: 750;
    letter-spacing: -0.02em;
    margin: 2px 0;
  }
  .cols {
    display: grid;
    grid-template-columns: minmax(0, 1.6fr) minmax(300px, 1fr);
    gap: 16px;
    align-items: start;
  }
  .rightcol {
    display: grid;
    gap: 16px;
  }
  .pad {
    padding: 18px;
  }
  .sh {
    display: flex;
    align-items: center;
    margin-bottom: 12px;
  }
  .glist {
    display: grid;
    gap: 10px;
  }
  .selbar {
    position: sticky;
    bottom: 0;
    display: flex;
    align-items: center;
    gap: 8px;
    margin-top: 12px;
    padding: 10px 12px;
    border-radius: 12px;
    background: var(--bg-sunk);
  }
  .drive {
    display: block;
    width: 100%;
    text-align: left;
    padding: 10px;
    border-radius: 11px;
  }
  .drive:hover {
    background: var(--bg-sunk);
  }
  .dtop {
    display: flex;
    align-items: center;
    gap: 8px;
    margin-bottom: 8px;
  }
  .dn {
    flex: 1;
    font-weight: 600;
  }
  .dmeta {
    display: flex;
    justify-content: space-between;
    font-size: 12px;
    margin-top: 6px;
  }
  .junk {
    display: flex;
    width: 100%;
    align-items: center;
    gap: 12px;
    padding: 10px;
    border-radius: 11px;
    text-align: left;
    color: var(--text-2);
  }
  .junk:hover:not(:disabled) {
    background: var(--bg-sunk);
  }
  .junk:disabled {
    opacity: 0.5;
  }
  .jt {
    flex: 1;
    font-weight: 550;
  }
  .jb {
    font-weight: 650;
  }
  .welcome {
    padding: 48px;
    display: grid;
    justify-items: center;
    text-align: center;
    gap: 12px;
  }
  .welcome p {
    max-width: 560px;
    margin: 0 0 10px;
    line-height: 1.6;
  }
  .vols {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(280px, 1fr));
    gap: 10px;
    width: 100%;
    max-width: 760px;
  }
  .vol {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 14px 16px;
    text-align: left;
  }
  .vol:hover {
    border-color: var(--accent);
  }
  .vl {
    flex: 1;
    min-width: 0;
  }
  .vn {
    font-weight: 650;
  }
  @media (max-width: 1180px) {
    .legend {
      display: none;
    }
  }
</style>
