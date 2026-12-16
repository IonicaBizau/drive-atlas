<script lang="ts">
  import { convertFileSrc } from "@tauri-apps/api/core";
  import FileIcon from "./FileIcon.svelte";

  let { path, size = 34, ext = "jpg" }: { path: string; size?: number; ext?: string } = $props();
  let failed = $state(false);
  let visible = $state(false);
  let el: HTMLElement;

  $effect(() => {
    const io = new IntersectionObserver(
      (e) => {
        if (e[0].isIntersecting) {
          visible = true;
          io.disconnect();
        }
      },
      { rootMargin: "200px" },
    );
    io.observe(el);
    return () => io.disconnect();
  });
</script>

<span class="th" class:failed bind:this={el} style="width:{size}px;height:{size}px">
  {#if failed}
    <FileIcon kind="file" {ext} {size} />
  {:else if visible}
    <img src={convertFileSrc(path)} alt="" loading="lazy" decoding="async" onerror={() => (failed = true)} />
  {/if}
</span>

<style>
  .th {
    display: block;
    border-radius: 9px;
    overflow: hidden;
    background: var(--bg-sunk);
    flex: none;
  }
  .th.failed {
    background: none;
  }
  img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
  }
</style>
