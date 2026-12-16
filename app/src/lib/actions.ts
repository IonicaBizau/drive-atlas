import { save } from "@tauri-apps/plugin-dialog";
import { api, type Item, type ItemRef } from "./api";
import { bytes, plural } from "./format";
import { ask, refresh, toast } from "./state.svelte";

const ref = (i: Item): ItemRef => ({ kind: i.kind, id: i.id });

export async function reveal(i: Item) {
  try {
    await api.reveal(ref(i));
  } catch (e) {
    toast("error", "Can't reveal", String(e));
  }
}

export async function openItem(i: Item) {
  try {
    await api.openItem(ref(i));
  } catch (e) {
    toast("error", "Can't open", String(e));
  }
}

/** Confirm, move to Trash, report. Returns true when something was trashed. */
export async function trashItems(items: Item[]): Promise<boolean> {
  if (!items.length) return false;
  const total = items.reduce((a, i) => a + i.size, 0);
  const what = items.length === 1 ? `“${items[0].name}”` : plural(items.length, "item");
  const ok = await ask(
    `Move ${what} to the Trash?`,
    `This frees ${bytes(total)}. Each item is re-checked against the index first, and the last copy of a duplicate is never removed. You can restore items from the Trash.`,
    "Move to Trash",
    true,
  );
  if (!ok) return false;
  try {
    const out = await api.trash(items.map(ref));
    if (out.trashed.length)
      toast("ok", `Moved ${plural(out.trashed.length, "item")} to the Trash`, `${bytes(out.freed_bytes)} freed`);
    if (out.failed.length) {
      const reasons = [...new Set(out.failed.map((f) => f[1]))].slice(0, 3).join(" · ");
      toast("error", `${plural(out.failed.length, "item")} skipped`, reasons, 9000);
    }
    refresh();
    return out.trashed.length > 0;
  } catch (e) {
    toast("error", "Couldn't move to Trash", String(e));
    return false;
  }
}

/** Ask where to save, then run `write(path)`, which returns the number of rows. */
export async function exportCsv(defaultName: string, what: string, write: (path: string) => Promise<number>) {
  const path = await save({ defaultPath: defaultName, filters: [{ name: "CSV", extensions: ["csv"] }] });
  if (!path) return;
  try {
    const n = await write(path);
    toast("ok", `Exported ${plural(n, what)}`, path);
  } catch (e) {
    toast("error", "Export failed", String(e));
  }
}
