import type { Progress } from "./api";

export type View = "dashboard" | "drives" | "duplicates" | "space" | "browse" | "search" | "settings";

export const ui = $state({
  view: "dashboard" as View,
  /** Bumped after scans, trashing etc. so views reload their data. */
  version: 0,
  job: null as null | { kind: string; progress: Progress | null; started: number },
  browse: { dirId: null as number | null, volumeId: null as number | null },
  space: { volumeId: null as number | null, list: "largest" as string },
  dupes: { kind: null as null | "file" | "dir" | "similar", volumeId: null as number | null, category: null as string | null, scope: null as null | "same" | "across" },
  searchQuery: "",
});

export function go(view: View) {
  ui.view = view;
}

export function browseTo(dirId: number | null, volumeId: number | null = null) {
  ui.browse = { dirId, volumeId };
  ui.view = "browse";
}

export function refresh() {
  ui.version++;
}

export interface Toast {
  id: number;
  kind: "ok" | "error" | "info";
  title: string;
  body?: string;
}

export const toasts = $state<Toast[]>([]);
let tid = 0;
export function toast(kind: Toast["kind"], title: string, body?: string, ms = 5000) {
  const id = ++tid;
  toasts.push({ id, kind, title, body });
  setTimeout(() => {
    const i = toasts.findIndex((t) => t.id === id);
    if (i >= 0) toasts.splice(i, 1);
  }, ms);
}

export const confirmState = $state({
  open: false,
  title: "",
  body: "",
  confirm: "OK",
  danger: false,
  resolve: null as null | ((v: boolean) => void),
});

export function ask(title: string, body: string, confirm = "OK", danger = false): Promise<boolean> {
  return new Promise((resolve) => {
    Object.assign(confirmState, { open: true, title, body, confirm, danger, resolve });
  });
}

export type Theme = "system" | "light" | "dark";
export function applyTheme(t: Theme, persist = true) {
  if (t === "system") delete document.documentElement.dataset.theme;
  else document.documentElement.dataset.theme = t;
  if (persist) localStorage.setItem("theme", t);
}
export function currentTheme(): Theme {
  return (localStorage.getItem("theme") as Theme) || "system";
}

/**
 * Start a background job. The job is marked as running *before* it starts, so a
 * job that finishes instantly (its "done" event racing the start call) can't
 * leave a stuck progress bar.
 */
export async function runJob(kind: string, start: () => Promise<unknown>): Promise<boolean> {
  if (ui.job) {
    toast("info", "Already busy", "Wait for the current scan to finish, or stop it.");
    return false;
  }
  ui.job = { kind, progress: null, started: Date.now() };
  try {
    await start();
    return true;
  } catch (e) {
    ui.job = null;
    toast("error", "Can't start", String(e));
    return false;
  }
}
