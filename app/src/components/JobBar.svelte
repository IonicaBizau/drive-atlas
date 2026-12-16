<script lang="ts">
  import { api } from "../lib/api";
  import { bytes, count, duration } from "../lib/format";
  import { ui } from "../lib/state.svelte";
  import Icon from "./Icon.svelte";

  const p = $derived(ui.job?.progress);
  let now = $state(Date.now());
  $effect(() => {
    const t = setInterval(() => (now = Date.now()), 500);
    return () => clearInterval(t);
  });
  const elapsed = $derived(ui.job ? now - ui.job.started : 0);

  const pct = $derived.by(() => {
    if (p?.type === "hash" && p.bytes_total > 0) return Math.min(100, (p.bytes_done / p.bytes_total) * 100);
    // Rescans: compare with last time's file count (capped, the drive may have grown).
    if (p?.type === "walk" && p.expected_files > 1000) return Math.min(99, (p.files / p.expected_files) * 100);
    return null;
  });
  const eta = $derived.by(() => {
    if (p?.type !== "hash" || !p.bytes_done || p.elapsed_ms < 1500) return "";
    const rate = p.bytes_done / p.elapsed_ms;
    const left = (p.bytes_total - p.bytes_done) / rate;
    return left > 1000 ? `about ${duration(left)} left` : "";
  });
</script>

{#if ui.job}
  <div class="job fade-up">
    <div class="spin"><Icon name="refresh" size={16} /></div>
    <div class="info">
      <div class="title">
        {#if !p}
          Starting…
        {:else if p.type === "walk"}
          Indexing — {count(p.files)} files in {count(p.dirs)} folders · {bytes(p.bytes)}
          <span class="faint">· {count(Math.round(p.files / Math.max(0.001, p.elapsed_ms / 1000)))} files/s</span>
        {:else if p.type === "writing"}
          Saving {count(p.files)} entries for {p.volume}…
        {:else if p.type === "hash"}
          {p.phase} — {count(p.files_done)} / {count(p.files_total)} files · {bytes(p.bytes_done)} of {bytes(p.bytes_total)}
          {#if eta}<span class="faint">· {eta}</span>{/if}
        {:else if p.type === "folders"}
          Comparing folders…
        {/if}
      </div>
      <div class="bar">
        {#if pct !== null}
          <span style="width:{pct}%;background:var(--gradient)"></span>
        {:else}
          <span class="indet"></span>
        {/if}
      </div>
      {#if p?.type === "walk" && p.current}
        <div class="cur ellipsis faint">{p.current}</div>
      {/if}
    </div>
    <span class="faint num t">{duration(elapsed)}</span>
    <button class="btn sm" onclick={() => api.cancelJob()}><Icon name="stop" size={13} /> Stop</button>
  </div>
{/if}

<style>
  .job {
    display: flex;
    align-items: center;
    gap: 14px;
    padding: 12px 18px;
    margin: 14px 32px 0;
    border-radius: var(--radius);
    background: var(--bg-elev);
    border: 1px solid var(--border);
    box-shadow: var(--shadow);
  }
  .spin {
    color: var(--accent);
    animation: spin 1.1s linear infinite;
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
  .info {
    flex: 1;
    min-width: 0;
  }
  .title {
    font-weight: 560;
    font-size: 13px;
    margin-bottom: 7px;
  }
  .cur {
    font-size: 11.5px;
    margin-top: 5px;
    font-family: var(--mono);
  }
  .t {
    font-size: 12px;
  }
  .bar {
    height: 6px;
    position: relative;
  }
  .indet {
    position: absolute;
    width: 30% !important;
    background: var(--gradient);
    border-radius: 99px;
    animation: indet 1.3s ease-in-out infinite;
  }
  @keyframes indet {
    0% {
      left: -30%;
    }
    100% {
      left: 100%;
    }
  }
</style>
