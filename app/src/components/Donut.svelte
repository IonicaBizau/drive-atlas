<script lang="ts">
  import { bytes } from "../lib/format";

  type Slice = { label: string; value: number; color: string };
  let {
    slices,
    size = 190,
    thickness = 26,
    center = "",
    sub = "",
  }: { slices: Slice[]; size?: number; thickness?: number; center?: string; sub?: string } = $props();

  let hover = $state<number | null>(null);
  const total = $derived(slices.reduce((a, s) => a + s.value, 0));
  const r = $derived((size - thickness) / 2);
  const c = $derived(2 * Math.PI * r);
  const arcs = $derived.by(() => {
    let off = 0;
    return slices.map((s) => {
      const len = total ? (s.value / total) * c : 0;
      const gap = slices.length > 1 && len > 4 ? 2 : 0;
      const a = { ...s, dash: `${Math.max(0, len - gap)} ${c}`, offset: -off };
      off += len;
      return a;
    });
  });
</script>

<div class="donut" style="width:{size}px;height:{size}px">
  <svg width={size} height={size} viewBox="0 0 {size} {size}">
    <circle cx={size / 2} cy={size / 2} {r} fill="none" stroke="var(--bg-sunk)" stroke-width={thickness} />
    {#each arcs as a, i}
      <circle
        role="presentation"
        cx={size / 2}
        cy={size / 2}
        {r}
        fill="none"
        stroke={a.color}
        stroke-width={hover === i ? thickness + 6 : thickness}
        stroke-dasharray={a.dash}
        stroke-dashoffset={a.offset}
        transform="rotate(-90 {size / 2} {size / 2})"
        onmouseenter={() => (hover = i)}
        onmouseleave={() => (hover = null)}
        style="transition: stroke-width .15s"
      />
    {/each}
  </svg>
  <div class="center">
    {#if hover !== null && arcs[hover]}
      <div class="v">{bytes(arcs[hover].value)}</div>
      <div class="s">{arcs[hover].label}</div>
    {:else}
      <div class="v">{center}</div>
      <div class="s">{sub}</div>
    {/if}
  </div>
</div>

<style>
  .donut {
    position: relative;
    flex: none;
  }
  .center {
    position: absolute;
    inset: 0;
    display: grid;
    place-content: center;
    text-align: center;
    pointer-events: none;
    padding: 0 40px;
  }
  .v {
    font-size: 20px;
    font-weight: 700;
    letter-spacing: -0.02em;
  }
  .s {
    font-size: 12px;
    color: var(--muted);
    max-width: 110px;
  }
</style>
