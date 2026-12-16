<script lang="ts">
  import type { TreeNode } from "../lib/api";
  import { bytes } from "../lib/format";

  let { nodes, onopen }: { nodes: TreeNode[]; onopen: (n: TreeNode) => void } = $props();

  let w = $state(800);
  let h = $state(420);

  const PALETTE = ["#5b5bf0", "#0ea5e9", "#8b5cf6", "#10b981", "#f59e0b", "#f43f5e", "#06b6d4", "#6366f1", "#14b8a6", "#ec4899"];

  type Rect = { n: TreeNode; x: number; y: number; w: number; h: number; color: string };

  // Squarified treemap (Bruls et al.).
  function layout(items: TreeNode[], W: number, H: number): Rect[] {
    const total = items.reduce((a, b) => a + b.size, 0);
    if (!total || W <= 0 || H <= 0) return [];
    const scale = (W * H) / total;
    const areas = items.map((n) => ({ n, a: n.size * scale }));
    const out: Rect[] = [];
    let x = 0,
      y = 0,
      cw = W,
      ch = H;
    let row: { n: TreeNode; a: number }[] = [];
    const worst = (r: { a: number }[], side: number) => {
      const s = r.reduce((a, b) => a + b.a, 0);
      const mx = Math.max(...r.map((q) => q.a));
      const mn = Math.min(...r.map((q) => q.a));
      return Math.max((side * side * mx) / (s * s), (s * s) / (side * side * mn));
    };
    const flush = () => {
      const s = row.reduce((a, b) => a + b.a, 0);
      if (cw >= ch) {
        const rw = s / ch;
        let yy = y;
        for (const q of row) {
          const rh = q.a / rw;
          out.push({ n: q.n, x, y: yy, w: rw, h: rh, color: "" });
          yy += rh;
        }
        x += rw;
        cw -= rw;
      } else {
        const rh = s / cw;
        let xx = x;
        for (const q of row) {
          const rw = q.a / rh;
          out.push({ n: q.n, x: xx, y, w: rw, h: rh, color: "" });
          xx += rw;
        }
        y += rh;
        ch -= rh;
      }
      row = [];
    };
    for (const it of areas) {
      const side = Math.min(cw, ch);
      if (row.length === 0 || worst([...row, it], side) <= worst(row, side)) row.push(it);
      else {
        flush();
        row.push(it);
      }
    }
    if (row.length) flush();
    out.forEach((r, i) => (r.color = r.n.id === null ? "#94a3b8" : PALETTE[i % PALETTE.length]));
    return out;
  }

  const rects = $derived(layout(nodes.filter((n) => n.size > 0).slice(0, 60), w, h));
</script>

<div class="tm" bind:clientWidth={w} bind:clientHeight={h}>
  {#each rects as r (r.n.id ?? -1)}
    <button
      class="cell"
      class:files={r.n.id === null}
      style="left:{r.x}px;top:{r.y}px;width:{r.w}px;height:{r.h}px;--c:{r.color}"
      title="{r.n.name} — {bytes(r.n.size)}"
      disabled={r.n.id === null}
      onclick={() => onopen(r.n)}
    >
      {#if r.w > 70 && r.h > 34}
        <span class="name ellipsis">{r.n.name}</span>
        <span class="size">{bytes(r.n.size)}</span>
      {/if}
      {#if r.n.is_dupe && r.w > 30 && r.h > 20}<span class="dupe">dup</span>{:else if r.n.is_pkg && r.w > 40 && r.h > 20}<span class="dupe">pkg</span>{/if}
    </button>
  {/each}
</div>

<style>
  .tm {
    position: relative;
    width: 100%;
    height: 100%;
    min-height: 300px;
  }
  .cell {
    position: absolute;
    padding: 0;
    border: 2px solid var(--bg-elev);
    border-radius: 9px;
    background: color-mix(in srgb, var(--c) 82%, transparent);
    color: white;
    text-align: left;
    display: flex;
    flex-direction: column;
    justify-content: flex-end;
    padding: 8px 10px;
    overflow: hidden;
    transition: filter 0.12s;
  }
  .cell:hover:not(:disabled) {
    filter: brightness(1.12);
  }
  .cell.files {
    background: repeating-linear-gradient(135deg, #94a3b8 0 8px, #a3b0c2 8px 16px);
    cursor: default;
  }
  .name {
    font-weight: 650;
    font-size: 13px;
    text-shadow: 0 1px 2px rgba(0, 0, 0, 0.25);
  }
  .size {
    font-size: 12px;
    opacity: 0.9;
  }
  .dupe {
    position: absolute;
    top: 6px;
    right: 6px;
    font-size: 10px;
    font-weight: 700;
    text-transform: uppercase;
    background: rgba(0, 0, 0, 0.3);
    padding: 1px 5px;
    border-radius: 5px;
  }
</style>
