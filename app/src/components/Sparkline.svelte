<script lang="ts">
  import { bytes, date } from "../lib/format";

  type Pt = { ts: number; v: number };
  let {
    points,
    width = 120,
    height = 32,
    color = "var(--accent)",
    axes = false,
  }: { points: Pt[]; width?: number; height?: number; color?: string; axes?: boolean } = $props();

  let hover = $state<number | null>(null);
  const pad = $derived(axes ? 6 : 2);
  const geo = $derived.by(() => {
    if (points.length < 2) return null;
    const t0 = points[0].ts;
    const t1 = points[points.length - 1].ts;
    const vs = points.map((p) => p.v);
    let lo = Math.min(...vs);
    let hi = Math.max(...vs);
    if (hi === lo) {
      hi += 1;
      lo -= 1;
    }
    const x = (t: number) => pad + ((t - t0) / Math.max(1, t1 - t0)) * (width - 2 * pad);
    const y = (v: number) => height - pad - ((v - lo) / (hi - lo)) * (height - 2 * pad);
    const xy = points.map((p) => [x(p.ts), y(p.v)] as const);
    const line = xy.map(([a, b], i) => `${i ? "L" : "M"}${a.toFixed(1)},${b.toFixed(1)}`).join(" ");
    const area = `${line} L${xy[xy.length - 1][0].toFixed(1)},${height - pad} L${xy[0][0].toFixed(1)},${height - pad} Z`;
    return { xy, line, area };
  });

  function onmove(e: MouseEvent) {
    if (!geo) return;
    const r = (e.currentTarget as SVGElement).getBoundingClientRect();
    const mx = ((e.clientX - r.left) / r.width) * width;
    let best = 0;
    geo.xy.forEach(([a], i) => {
      if (Math.abs(a - mx) < Math.abs(geo.xy[best][0] - mx)) best = i;
    });
    hover = best;
  }
</script>

{#if geo}
  <div class="spark" style="width:{width}px;height:{height}px">
    <svg {width} {height} viewBox="0 0 {width} {height}" role="img" onmousemove={onmove} onmouseleave={() => (hover = null)}>
      <path d={geo.area} fill={color} opacity="0.12" />
      <path d={geo.line} fill="none" stroke={color} stroke-width={axes ? 2.2 : 1.6} stroke-linejoin="round" stroke-linecap="round" />
      {#if hover !== null}
        <line x1={geo.xy[hover][0]} x2={geo.xy[hover][0]} y1="0" y2={height} stroke="var(--border-strong)" stroke-dasharray="3 3" />
        <circle cx={geo.xy[hover][0]} cy={geo.xy[hover][1]} r="3.5" fill={color} />
      {:else}
        <circle cx={geo.xy[geo.xy.length - 1][0]} cy={geo.xy[geo.xy.length - 1][1]} r="2.5" fill={color} />
      {/if}
    </svg>
    {#if hover !== null}
      <div class="tip" style="left:{Math.min(width - 120, Math.max(0, geo.xy[hover][0] - 60))}px">
        <b>{bytes(points[hover].v)}</b> · {date(points[hover].ts)}
      </div>
    {/if}
  </div>
{/if}

<style>
  .spark {
    position: relative;
    flex: none;
  }
  svg {
    display: block;
    overflow: visible;
  }
  .tip {
    position: absolute;
    top: -26px;
    width: 120px;
    text-align: center;
    font-size: 11px;
    white-space: nowrap;
    background: var(--bg-elev);
    border: 1px solid var(--border);
    border-radius: 6px;
    padding: 2px 6px;
    box-shadow: var(--shadow);
    pointer-events: none;
    z-index: 3;
  }
</style>
