export function bytes(n: number | null | undefined, digits = 1): string {
  if (!n || n <= 0) return "0 B";
  const u = ["B", "KB", "MB", "GB", "TB", "PB"];
  let i = 0;
  let v = n;
  while (v >= 1000 && i < u.length - 1) {
    v /= 1000;
    i++;
  }
  return i === 0 ? `${n} B` : `${v >= 100 ? v.toFixed(0) : v.toFixed(digits)} ${u[i]}`;
}

/** Splits a size into number and unit, for big hero numbers. */
export function bytesParts(n: number): [string, string] {
  const s = bytes(n);
  const i = s.lastIndexOf(" ");
  return [s.slice(0, i), s.slice(i + 1)];
}

export function count(n: number | null | undefined): string {
  return (n ?? 0).toLocaleString();
}

export function plural(n: number, one: string, many = one + "s"): string {
  return `${count(n)} ${n === 1 ? one : many}`;
}

export function date(secs: number): string {
  if (!secs) return "—";
  return new Date(secs * 1000).toLocaleDateString(undefined, { year: "numeric", month: "short", day: "numeric" });
}

export function ago(secs: number): string {
  if (!secs) return "never";
  const d = Date.now() / 1000 - secs;
  if (d < 60) return "just now";
  if (d < 3600) return `${Math.floor(d / 60)} min ago`;
  if (d < 86400) return `${Math.floor(d / 3600)} h ago`;
  if (d < 86400 * 30) return `${Math.floor(d / 86400)} days ago`;
  return date(secs);
}

export function duration(ms: number): string {
  if (ms < 1000) return `${ms} ms`;
  const s = ms / 1000;
  if (s < 60) return `${s.toFixed(1)} s`;
  return `${Math.floor(s / 60)} min ${Math.round(s % 60)} s`;
}

export const CATEGORY_COLORS: Record<string, string> = {
  Videos: "#8b5cf6",
  Photos: "#0ea5e9",
  Audio: "#f59e0b",
  Archives: "#10b981",
  "Apps & installers": "#f43f5e",
  Documents: "#6366f1",
  Code: "#64748b",
  Other: "#a1a1aa",
};

const EXT_CAT: Record<string, string> = {};
const CATS: Record<string, string[]> = {
  Videos: ["mp4", "mov", "mkv", "avi", "wmv", "m4v", "webm", "flv", "mpg", "mpeg", "mts", "m2ts", "3gp", "vob", "fcpbundle", "imovielibrary", "tvlibrary", "theater", "fcpxmld"],
  Photos: ["jpg", "jpeg", "png", "gif", "heic", "heif", "tif", "tiff", "bmp", "webp", "raw", "cr2", "cr3", "nef", "arw", "dng", "psd", "svg", "avif", "photoslibrary", "photolibrary", "migratedphotolibrary", "aplibrary", "lrlibrary", "lrdata", "lrcat"],
  Audio: ["mp3", "m4a", "aac", "flac", "wav", "aiff", "aif", "ogg", "opus", "wma", "logicx", "logic", "band", "musiclibrary"],
  Archives: ["zip", "rar", "7z", "tar", "gz", "tgz", "bz2", "xz", "zst"],
  "Apps & installers": ["dmg", "iso", "pkg", "exe", "msi", "img", "vmdk", "vdi", "appimage", "deb", "rpm", "ipsw", "sparsebundle", "app", "mpkg", "xip"],
  Documents: ["pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "txt", "md", "rtf", "pages", "numbers", "key", "epub", "csv", "rtfd", "scriv", "graffle"],
  Code: ["rs", "js", "ts", "py", "go", "java", "swift", "c", "h", "cpp", "html", "css", "json", "yml", "yaml", "toml", "sh", "xcodeproj", "xcworkspace", "framework", "bundle", "plugin", "kext", "vst", "vst3", "component"],
};
for (const [c, exts] of Object.entries(CATS)) for (const e of exts) EXT_CAT[e] = c;

export function categoryOf(ext: string): string {
  return EXT_CAT[ext] ?? "Other";
}

const THUMB_EXTS = new Set(["jpg", "jpeg", "png", "gif", "webp", "heic", "heif", "bmp", "avif", "tif", "tiff"]);
export function isImage(ext: string): boolean {
  return THUMB_EXTS.has(ext);
}

export function debounce<T extends (...a: any[]) => void>(fn: T, ms: number): T {
  let t: ReturnType<typeof setTimeout> | undefined;
  return ((...a: any[]) => {
    clearTimeout(t);
    t = setTimeout(() => fn(...a), ms);
  }) as T;
}

/** Folder of an item inside its drive, e.g. "/Photos/2019". */
export function parentPath(rel: string): string {
  const i = rel.lastIndexOf("/");
  return "/" + (i < 0 ? "" : rel.slice(0, i));
}

/** Split `text` into plain/match parts for every (case-insensitive) occurrence of the query's words. */
export function highlight(text: string, query: string): { t: string; m: boolean }[] {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  if (!words.length) return [{ t: text, m: false }];
  const lower = text.toLowerCase();
  const hit = new Array(text.length).fill(false);
  for (const w of words) {
    let i = lower.indexOf(w);
    while (i >= 0) {
      for (let k = i; k < i + w.length; k++) hit[k] = true;
      i = lower.indexOf(w, i + w.length);
    }
  }
  const out: { t: string; m: boolean }[] = [];
  for (let i = 0; i < text.length; i++) {
    const last = out[out.length - 1];
    if (last && last.m === hit[i]) last.t += text[i];
    else out.push({ t: text[i], m: hit[i] });
  }
  return out;
}
