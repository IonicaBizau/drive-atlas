<script lang="ts">
  import { onMount } from "svelte";
  import { listen } from "@tauri-apps/api/event";
  import { api, type JobDone, type Progress } from "./lib/api";
  import { bytes, count, duration, plural } from "./lib/format";
  import { applyTheme, go, refresh, runJob, toast, ui, type Theme, type View } from "./lib/state.svelte";
  import Icon from "./components/Icon.svelte";
  import JobBar from "./components/JobBar.svelte";
  import Overlays from "./components/Overlays.svelte";
  import Dashboard from "./views/Dashboard.svelte";
  import Drives from "./views/Drives.svelte";
  import Duplicates from "./views/Duplicates.svelte";
  import Space from "./views/Space.svelte";
  import Browse from "./views/Browse.svelte";
  import Search from "./views/Search.svelte";
  import Settings from "./views/Settings.svelte";

  const NAV: { view: View; label: string; icon: string; key: string }[] = [
    { view: "dashboard", label: "Overview", icon: "home", key: "1" },
    { view: "drives", label: "Drives", icon: "drive", key: "2" },
    { view: "search", label: "Search", icon: "search", key: "3" },
    { view: "browse", label: "Browse", icon: "folder", key: "4" },
    { view: "space", label: "Space", icon: "pie", key: "5" },
    { view: "duplicates", label: "Duplicates", icon: "copy", key: "6" },
  ];

  let stats = $state<{ wasted: number; drives: number; online: number }>({ wasted: 0, drives: 0, online: 0 });

  $effect(() => {
    ui.version;
    api.summary().then((o) => {
      stats = { wasted: o.wasted_bytes, drives: o.volumes.length, online: o.volumes.filter((v) => v.online).length };
    }).catch(() => {});
  });

  onMount(() => {
    api.startup().then((s) => {
      if (s.theme) applyTheme(s.theme as Theme, false);
      if (s.query) ui.searchQuery = s.query;
      if (s.scan)
        runJob("scan", () => api.startScan([s.scan!]));
      if (s.view === "browse" && s.query) {
        api.summary().then((o) => {
          const v = o.volumes.find((v) => v.label === s.query);
          if (v) ui.browse = { dirId: null, volumeId: v.id };
          ui.searchQuery = "";
          go("browse");
        });
      } else if (s.view) {
        if (s.view === "duplicates" && s.query) {
          ui.dupes.kind = s.query as any;
          ui.searchQuery = "";
        }
        go(s.view as View);
      }
    });
    api.jobRunning().then((r) => {
      if (r) ui.job = { kind: "scan", progress: null, started: Date.now() };
    });
    const un1 = listen<Progress>("job-progress", (e) => {
      if (!ui.job) ui.job = { kind: "scan", progress: null, started: Date.now() };
      const prev = ui.job.progress?.type;
      ui.job.progress = e.payload;
      // The index is written before duplicate hashing starts: show it right away.
      if ((prev === "walk" || prev === "writing") && (e.payload.type === "hash" || e.payload.type === "folders")) refresh();
    });
    const un2 = listen<JobDone>("job-done", (e) => {
      const d = e.payload;
      ui.job = null;
      if (!d.ok) toast("error", "Scan failed", d.error ?? "", 10000);
      else if (d.report?.cancelled) toast("info", "Stopped", "Nothing was changed for the unfinished part.");
      else if (d.kind === "scan") {
        const r = d.report;
        const dup = r.dupes ? ` · ${bytes(r.dupes.wasted_bytes)} reclaimable` : "";
        toast("ok", `Indexed ${plural(r.files, "file")}`, `${bytes(r.bytes)} in ${duration(r.total_ms)}${dup}`, 8000);
        if (r.errors > 0)
          toast(
            "info",
            `${plural(r.errors, "item")} couldn't be read`,
            navigator.userAgent.includes("Mac")
              ? "Grant DriveAtlas Full Disk Access in System Settings → Privacy & Security to index everything."
              : "Check that you have permission to read those folders.",
            10000,
          );
      } else {
        const r = d.report;
        toast("ok", "Duplicate check finished", `${count(r.file_groups + r.dir_groups)} sets · ${bytes(r.wasted_bytes)} reclaimable`, 8000);
      }
      refresh();
    });
    // Notice drives being plugged in or out.
    let known: Map<number, boolean> | null = null;
    const watch = setInterval(async () => {
      if (ui.job) return;
      try {
        const vols = await api.onlineStatus();
        const now = new Map(vols.map((v) => [v.id, v.online]));
        if (known) {
          const plugged: number[] = [];
          for (const v of vols) {
            const was = known.get(v.id);
            if (was === false && v.online) plugged.push(v.id);
            if (was !== undefined && was !== v.online)
              toast(v.online ? "ok" : "info", v.online ? `${v.label} connected` : `${v.label} disconnected`,
                v.online ? "Its files can be opened and cleaned up again." : "It stays searchable from the index.");
          }
          if (plugged.length && !ui.job) {
            const st = await api.getSettings();
            if (st.auto_rescan) {
              try {
                await runJob("scan", () => api.startRescan(plugged));
              } catch {}
            }
          }
          if ([...now].some(([id, on]) => known!.get(id) !== on)) refresh();
        }
        known = now;
      } catch {}
    }, 8000);
    const onKey = (e: KeyboardEvent) => {
      const mod = e.metaKey || e.ctrlKey;
      if (mod && e.key.toLowerCase() === "k") {
        e.preventDefault();
        go("search");
        setTimeout(() => document.getElementById("search-input")?.focus(), 30);
      } else if (mod && e.key === ",") {
        e.preventDefault();
        go("settings");
      } else if (mod && NAV.some((n) => n.key === e.key)) {
        e.preventDefault();
        go(NAV.find((n) => n.key === e.key)!.view);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => {
      un1.then((f) => f());
      un2.then((f) => f());
      window.removeEventListener("keydown", onKey);
      clearInterval(watch);
    };
  });
</script>

<div class="shell">
  <aside class="side">
    <div class="drag" data-tauri-drag-region></div>
    <div class="brand" data-tauri-drag-region>
      <img src="/icon.png" alt="" width="30" height="30" />
      <div>
        <div class="bname">DriveAtlas</div>
        <div class="bsub">{stats.drives ? `${stats.online} of ${stats.drives} drives connected` : "No drives indexed yet"}</div>
      </div>
    </div>
    <button class="searchbox" onclick={() => { go("search"); setTimeout(() => document.getElementById("search-input")?.focus(), 30); }}>
      <Icon name="search" size={15} /> <span>Search all drives</span> <kbd>⌘K</kbd>
    </button>
    <nav>
      {#each NAV as n}
        <button class="nav" class:on={ui.view === n.view} onclick={() => go(n.view)}>
          <Icon name={n.icon} size={18} />
          <span>{n.label}</span>
          {#if n.view === "duplicates" && stats.wasted > 0}
            <span class="pill">{bytes(stats.wasted, 0)}</span>
          {/if}
        </button>
      {/each}
    </nav>
    <div class="spacer"></div>
    <button class="nav" class:on={ui.view === "settings"} onclick={() => go("settings")}>
      <Icon name="settings" size={18} /><span>Settings</span>
    </button>
  </aside>
  <main>
    <div class="topdrag" data-tauri-drag-region></div>
    <JobBar />
    <div class="scroll">
      {#key ui.view}
        <div class="fade-up">
          {#if ui.view === "dashboard"}<Dashboard />
          {:else if ui.view === "drives"}<Drives />
          {:else if ui.view === "duplicates"}<Duplicates />
          {:else if ui.view === "space"}<Space />
          {:else if ui.view === "browse"}<Browse />
          {:else if ui.view === "search"}<Search />
          {:else if ui.view === "settings"}<Settings />
          {/if}
        </div>
      {/key}
    </div>
  </main>
</div>
<Overlays />

<style>
  .shell {
    display: flex;
    height: 100vh;
  }
  .side {
    width: 236px;
    flex: none;
    background: var(--sidebar);
    border-right: 1px solid var(--border);
    display: flex;
    flex-direction: column;
    padding: 0 12px 14px;
  }
  .drag {
    height: 34px;
    flex: none;
  }
  .brand {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 4px 8px 16px;
  }
  .brand img {
    border-radius: 7px;
    pointer-events: none;
  }
  .bname {
    font-weight: 700;
    letter-spacing: -0.01em;
  }
  .bsub {
    font-size: 11.5px;
    color: var(--muted);
  }
  .searchbox {
    display: flex;
    align-items: center;
    gap: 8px;
    height: 34px;
    padding: 0 10px;
    border-radius: 10px;
    background: var(--bg-elev);
    border: 1px solid var(--border);
    color: var(--muted);
    margin-bottom: 14px;
    font-size: 13px;
  }
  .searchbox span {
    flex: 1;
    text-align: left;
  }
  kbd {
    font: 11px var(--mono);
    background: var(--bg-sunk);
    border: 1px solid var(--border);
    border-radius: 5px;
    padding: 1px 5px;
  }
  nav {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .nav {
    display: flex;
    align-items: center;
    gap: 11px;
    height: 36px;
    padding: 0 10px;
    border-radius: 10px;
    color: var(--text-2);
    font-weight: 540;
    transition: background 0.12s, color 0.12s;
  }
  .nav span {
    flex: 1;
    text-align: left;
  }
  .nav:hover {
    background: color-mix(in srgb, var(--text) 6%, transparent);
  }
  .nav.on {
    background: var(--bg-elev);
    color: var(--accent-text);
    box-shadow: var(--shadow);
  }
  .pill {
    flex: none !important;
    font-size: 11px;
    font-weight: 650;
    padding: 1px 7px;
    border-radius: 99px;
    background: var(--accent-soft);
    color: var(--accent-text);
  }
  main {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    position: relative;
  }
  .topdrag {
    position: absolute;
    top: 0;
    left: 0;
    right: 0;
    height: 28px;
    z-index: 5;
  }
  .scroll {
    flex: 1;
    overflow-y: auto;
    overflow-x: hidden;
  }
</style>
