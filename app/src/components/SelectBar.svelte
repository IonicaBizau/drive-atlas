<script lang="ts">
  import type { SvelteMap } from "svelte/reactivity";
  import type { Item } from "../lib/api";
  import { bytes, count } from "../lib/format";
  import { trashItems } from "../lib/actions";
  import Icon from "./Icon.svelte";

  let { selected }: { selected: SvelteMap<string, Item> } = $props();
  const total = $derived([...selected.values()].reduce((a, i) => a + i.size, 0));

  async function go() {
    if (await trashItems([...selected.values()])) selected.clear();
  }
</script>

<svelte:window onkeydown={(e) => e.key === "Escape" && selected.size && selected.clear()} />

{#if selected.size}
  <div class="footer fade-up">
    <div class="ft card">
      <div>
        <div style="font-weight:650">{count(selected.size)} selected</div>
        <div class="muted" style="font-size:12.5px">{bytes(total)} will be freed · Esc to clear</div>
      </div>
      <div class="spacer"></div>
      <button class="btn" onclick={() => selected.clear()}>Clear</button>
      <button class="btn danger" onclick={go}><Icon name="trash" size={15} /> Move to Trash</button>
    </div>
  </div>
{/if}

<style>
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
