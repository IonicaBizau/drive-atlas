<script lang="ts">
  import Icon from "./Icon.svelte";
  import { CATEGORY_COLORS, categoryOf } from "../lib/format";

  let { kind, ext = "", size = 34 }: { kind: "file" | "dir"; ext?: string; size?: number } = $props();

  const ICONS: Record<string, string> = {
    Videos: "video",
    Photos: "image",
    Audio: "music",
    Archives: "archive",
    "Disk images & installers": "disc",
    Documents: "doc",
    Code: "code",
    Other: "file",
  };
  const cat = $derived(categoryOf(ext));
  const color = $derived(kind === "dir" ? "#5b5bf0" : CATEGORY_COLORS[cat]);
</script>

<span class="fi" style="--c:{color};width:{size}px;height:{size}px">
  <Icon name={kind === "dir" ? "folder" : ICONS[cat]} size={Math.round(size * 0.53)} />
</span>

<style>
  .fi {
    display: grid;
    place-items: center;
    border-radius: 9px;
    color: var(--c);
    background: color-mix(in srgb, var(--c) 13%, transparent);
    flex: none;
  }
</style>
