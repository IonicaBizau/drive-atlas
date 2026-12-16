<script lang="ts">
  import Icon from "./Icon.svelte";
  import { CATEGORY_COLORS, categoryOf } from "../lib/format";

  let { kind, ext = "", size = 34, pkg = false }: { kind: "file" | "dir"; ext?: string; size?: number; pkg?: boolean } =
    $props();

  const ICONS: Record<string, string> = {
    Videos: "video",
    Photos: "image",
    Audio: "music",
    Archives: "archive",
    "Apps & installers": "disc",
    Documents: "doc",
    Code: "code",
    Other: "file",
  };
  const cat = $derived(categoryOf(ext));
  // Packages look like the kind of file they are (a Logic project is audio).
  const asDir = $derived(kind === "dir" && !pkg);
  const color = $derived(asDir ? "#5b5bf0" : CATEGORY_COLORS[cat]);
</script>

<span class="fi" class:pkg style="--c:{color};width:{size}px;height:{size}px">
  <Icon name={asDir ? "folder" : ICONS[cat]} size={Math.round(size * 0.53)} />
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
  .fi.pkg {
    box-shadow: inset 0 0 0 1.5px color-mix(in srgb, var(--c) 45%, transparent);
  }
</style>
