<script lang="ts">
  import { onMount } from "svelte";
  import { api, type Settings } from "../lib/api";
  import { bytes, debounce } from "../lib/format";
  import { applyTheme, currentTheme, toast, type Theme } from "../lib/state.svelte";
  import Icon from "../components/Icon.svelte";

  let s = $state<Settings | null>(null);
  let info = $state<{ path: string; size: number } | null>(null);
  let newPattern = $state("");
  let newPkg = $state("");
  function addPkg() {
    const e = newPkg.trim().replace(/^\./, "").toLowerCase();
    if (!s || !e || s.packages.includes(e)) return;
    s.packages.push(e);
    newPkg = "";
    save();
  }
  let saved = $state(false);
  let theme = $state<Theme>(currentTheme());

  onMount(async () => {
    s = await api.getSettings();
    info = await api.indexInfo();
  });

  const save = debounce(async () => {
    if (!s) return;
    try {
      await api.saveSettings($state.snapshot(s));
      saved = true;
      setTimeout(() => (saved = false), 1500);
    } catch (e) {
      toast("error", "Couldn't save settings", String(e));
    }
  }, 300);

  const groups = $derived.by(() => {
    const m = new Map<string, number[]>();
    s?.excludes.forEach((r, i) => {
      if (!m.has(r.group)) m.set(r.group, []);
      m.get(r.group)!.push(i);
    });
    return [...m.entries()];
  });

  const GROUP_INFO: Record<string, string> = {
    Development: "Dependency, build and VCS folders — usually huge, regenerable and full of tiny duplicates.",
    System: "Operating-system metadata folders.",
    Optional: "Off by default. App bundles and photo libraries are treated as packages you rarely want to dig into.",
    Custom: "Your own rules. A name or glob (e.g. Temp*, *.bak) matches folder names; include a / to match full paths.",
  };

  function add() {
    const p = newPattern.trim();
    if (!s || !p) return;
    s.excludes.push({ pattern: p, group: "Custom", enabled: true });
    newPattern = "";
    save();
  }

  async function reset() {
    if (!s) return;
    s.excludes = await api.defaultExcludes();
    save();
  }

  const SIZES = [
    [1, "Any size"],
    [1024, "1 KB"],
    [4096, "4 KB"],
    [65536, "64 KB"],
    [1_000_000, "1 MB"],
    [10_000_000, "10 MB"],
  ] as const;
</script>

<div class="page narrow">
  <div class="page-head">
    <div>
      <h1>Settings</h1>
      <div class="sub">Changes are saved automatically.</div>
    </div>
    <div class="spacer"></div>
    {#if saved}<span class="badge ok fade-up"><Icon name="check" size={13} /> Saved</span>{/if}
  </div>

  {#if s}
    <section class="card sec">
      <h2>Appearance</h2>
      <div class="opt">
        <div>
          <div class="ot">Theme</div>
          <div class="faint small">Follow the system, or force light or dark.</div>
        </div>
        <div class="seg">
          {#each [["system", "System"], ["light", "Light"], ["dark", "Dark"]] as [v, l]}
            <button class:on={theme === v} onclick={() => { theme = v as Theme; applyTheme(theme); }}>{l}</button>
          {/each}
        </div>
      </div>
    </section>

    <section class="card sec">
      <h2>Skipped folders</h2>
      <p class="muted">Matching folders are never entered while indexing, so they cost no time at all. Changes apply the next time a drive is scanned.</p>
      {#each groups as [g, idxs]}
        <div class="grp">
          <div class="gh">
            <h3>{g}</h3>
            <span class="faint small">{GROUP_INFO[g] ?? ""}</span>
          </div>
          <div class="chips">
            {#each idxs as i}
              {@const r = s.excludes[i]}
              <label class="chip" class:on={r.enabled} title={r.when_sibling ? `Only when next to ${r.when_sibling}` : r.pattern}>
                <input type="checkbox" bind:checked={r.enabled} onchange={save} />
                <span class="mono">{r.pattern}</span>
                {#if r.when_sibling}<span class="faint small">+{r.when_sibling}</span>{/if}
                {#if g === "Custom"}
                  <button class="rm" title="Remove" onclick={(e) => { e.preventDefault(); s!.excludes.splice(i, 1); save(); }}><Icon name="x" size={12} /></button>
                {/if}
              </label>
            {/each}
          </div>
        </div>
      {/each}
      <div class="addrow">
        <input type="text" placeholder="Add a folder name or pattern, e.g. Temp or */cache" bind:value={newPattern} onkeydown={(e) => e.key === "Enter" && add()} />
        <button class="btn" onclick={add} disabled={!newPattern.trim()}><Icon name="plus" size={15} /> Add</button>
        <div class="spacer"></div>
        <button class="btn ghost" onclick={reset}>Reset to defaults</button>
      </div>
    </section>

    <section class="card sec">
      <h2>Packages</h2>
      <p class="muted">
        Folders with these extensions work like single files — Logic projects, photo libraries, apps. They're indexed as one
        item of their type, compared as a whole, and their contents are never listed or removed one by one.
      </p>
      <div class="chips">
        {#each s.packages as p, i (p)}
          <span class="chip on">
            <span class="mono">.{p}</span>
            <button class="rm" title="Remove" onclick={() => { s!.packages.splice(i, 1); save(); }}><Icon name="x" size={12} /></button>
          </span>
        {/each}
      </div>
      <div class="addrow">
        <input type="text" placeholder="Add an extension, e.g. fcpbundle" bind:value={newPkg} onkeydown={(e) => e.key === "Enter" && addPkg()} />
        <button class="btn" onclick={addPkg} disabled={!newPkg.trim()}><Icon name="plus" size={15} /> Add</button>
      </div>
      <p class="faint small" style="margin:10px 0 0">Changes apply the next time a drive is scanned.</p>
    </section>

    <section class="card sec">
      <h2>Duplicates</h2>
      <div class="opt">
        <div>
          <div class="ot">Smallest file to report</div>
          <div class="faint small">Tiny files are still compared inside folders that might be duplicates, so folder matching stays exact.</div>
        </div>
        <select bind:value={s.min_dupe_size} onchange={save}>
          {#each SIZES as [v, l]}<option value={v}>{l}</option>{/each}
        </select>
      </div>
      <label class="opt">
        <div>
          <div class="ot">Update the index when a known drive is connected</div>
          <div class="faint small">Rescans what you indexed on it before. Only changes are written.</div>
        </div>
        <input type="checkbox" bind:checked={s.auto_rescan} onchange={save} />
      </label>
      <label class="opt">
        <div>
          <div class="ot">Check for duplicates after every scan</div>
          <div class="faint small">Only new or changed files are read; everything else uses cached hashes.</div>
        </div>
        <input type="checkbox" bind:checked={s.find_dupes_after_scan} onchange={save} />
      </label>
      <label class="opt">
        <div>
          <div class="ot">Verify content before moving to Trash</div>
          <div class="faint small">Re-hashes each file right before removing it. Slower for huge files, but bullet-proof.</div>
        </div>
        <input type="checkbox" bind:checked={s.verify_before_trash} onchange={save} />
      </label>
      <label class="opt">
        <div>
          <div class="ot">Include hidden files and folders</div>
          <div class="faint small">Names starting with a dot.</div>
        </div>
        <input type="checkbox" bind:checked={s.include_hidden} onchange={save} />
      </label>
    </section>

    <section class="card sec">
      <h2>Performance</h2>
      <div class="opt">
        <div>
          <div class="ot">Threads per SSD</div>
          <div class="faint small">Parallel readers per solid-state drive. 16 is a good default.</div>
        </div>
        <input type="number" min="1" max="128" bind:value={s.ssd_threads} onchange={save} style="width:90px" />
      </div>
      <div class="opt">
        <div>
          <div class="ot">Threads per hard disk</div>
          <div class="faint small">Spinning disks are fastest with 1–2 sequential readers.</div>
        </div>
        <input type="number" min="1" max="16" bind:value={s.hdd_threads} onchange={save} style="width:90px" />
      </div>
    </section>

    <section class="card sec">
      <h2>Index</h2>
      <div class="opt">
        <div>
          <div class="ot">Database</div>
          <div class="faint small mono selectable">{info?.path}</div>
        </div>
        <span class="badge">{bytes(info?.size ?? 0)}</span>
      </div>
    </section>
  {/if}
</div>

<style>
  .narrow {
    max-width: 900px;
  }
  .small {
    font-size: 12.5px;
  }
  .sec {
    padding: 20px 22px;
    margin-bottom: 16px;
  }
  .sec > p {
    margin: 4px 0 14px;
  }
  .grp {
    margin: 14px 0;
  }
  .gh {
    display: flex;
    align-items: baseline;
    gap: 10px;
    margin-bottom: 8px;
  }
  .chips {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .chip {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    height: 30px;
    padding: 0 10px;
    border-radius: 9px;
    border: 1px solid var(--border);
    background: var(--bg-sunk);
    cursor: pointer;
    color: var(--muted);
    transition: all 0.12s;
  }
  .chip.on {
    background: var(--accent-soft);
    border-color: color-mix(in srgb, var(--accent) 35%, transparent);
    color: var(--accent-text);
  }
  .chip input {
    width: 14px;
    height: 14px;
  }
  .rm {
    display: grid;
    place-items: center;
    color: var(--muted);
    margin-right: -4px;
  }
  .addrow {
    display: flex;
    gap: 8px;
    margin-top: 16px;
  }
  .addrow input {
    width: 360px;
  }
  .opt {
    display: flex;
    align-items: center;
    gap: 20px;
    padding: 14px 0;
    border-top: 1px solid var(--border);
    cursor: default;
  }
  .opt:first-of-type {
    margin-top: 10px;
  }
  .opt > div {
    flex: 1;
  }
  .ot {
    font-weight: 560;
  }
</style>
