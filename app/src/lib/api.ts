import { invoke } from "@tauri-apps/api/core";

export type Kind = "file" | "dir";

export interface Item {
  kind: Kind;
  id: number;
  volume_id: number;
  volume_label: string;
  online: boolean;
  name: string;
  rel_path: string;
  display_path: string;
  abs_path: string | null;
  size: number;
  mtime: number;
  ext: string;
  file_count: number;
  is_dupe: boolean;
  covered: boolean;
  /** Folder that behaves like a file: Logic project, photo library, app… */
  is_pkg: boolean;
}

export interface VolumeRow {
  id: number;
  key: string;
  label: string;
  mount_point: string;
  fs_type: string;
  total_bytes: number;
  free_bytes: number;
  is_ssd: boolean | null;
  removable: boolean;
  last_seen: number;
  last_scan: number;
}

export interface VolumeStat extends VolumeRow {
  online: boolean;
  display_root: string;
  indexed_bytes: number;
  indexed_files: number;
  indexed_dirs: number;
  dupe_bytes: number;
}

export interface CategoryStat {
  name: string;
  files: number;
  bytes: number;
  wasted: number;
}

export interface Group {
  kind: Kind;
  hash: string;
  name: string;
  size: number;
  copies: number;
  wasted: number;
  file_count: number;
  entries: Item[];
}

export interface SimilarPair {
  a: Item;
  b: Item;
  shared_files: number;
  shared_bytes: number;
  a_only_files: number;
  b_only_files: number;
  similarity: number;
}

export interface FolderDiff {
  only_a: Item[];
  only_b: Item[];
  changed: [Item, Item][];
  same: number;
}

export interface HistoryPoint {
  volume_id: number;
  ts: number;
  indexed_bytes: number;
  files: number;
  used_bytes: number;
}

export interface JunkStat {
  key: string;
  title: string;
  files: number;
  bytes: number;
}

export interface Overview {
  volumes: VolumeStat[];
  total_files: number;
  total_bytes: number;
  total_dirs: number;
  wasted_bytes: number;
  wasted_file_bytes: number;
  wasted_dir_bytes: number;
  reclaim_now_bytes: number;
  same_drive_bytes: number;
  file_groups: number;
  dir_groups: number;
  categories: CategoryStat[];
  top_groups: Group[];
  junk: JunkStat[];
}

export interface Summary {
  volumes: VolumeStat[];
  total_files: number;
  total_bytes: number;
  wasted_bytes: number;
  wasted_file_bytes: number;
  wasted_dir_bytes: number;
  file_groups: number;
  dir_groups: number;
}

export const CATEGORIES = ["Videos", "Photos", "Audio", "Archives", "Documents", "Apps & installers", "Code", "Other"];

export interface MountedVolume {
  key: string;
  label: string;
  mount_point: string;
  fs_type: string;
  total_bytes: number;
  free_bytes: number;
  is_ssd: boolean | null;
  removable: boolean;
  display_root: string;
  indexed_id: number | null;
}

export interface SearchQuery {
  q: string;
  volume_ids?: number[];
  online?: boolean | null;
  category?: string | null;
  min_size?: number | null;
  max_size?: number | null;
  only_dupes?: boolean;
  include_dirs?: boolean;
  include_files?: boolean;
  sort?: string;
  limit?: number;
  offset?: number;
}

export interface SearchResult {
  dirs: Item[];
  files: Item[];
  elapsed_ms: number;
}

export interface DirListing {
  dir: Item;
  crumbs: { id: number; name: string }[];
  dirs: Item[];
  files: Item[];
  files_total: number;
}

export interface TreeNode {
  id: number | null;
  name: string;
  size: number;
  file_count: number;
  is_dupe: boolean;
  is_pkg: boolean;
}

export interface GroupQuery {
  kind?: Kind | null;
  category?: string | null;
  volume_id?: number | null;
  min_size?: number | null;
  q?: string | null;
  scope?: "same" | "across" | null;
  sort?: string;
  limit?: number;
  offset?: number;
}

export interface FileListQuery {
  kind: string;
  volume_id?: number | null;
  category?: string | null;
  limit?: number;
  offset?: number;
}

export interface ExcludeRule {
  pattern: string;
  group: string;
  enabled: boolean;
  when_sibling?: string | null;
}

export interface Settings {
  excludes: ExcludeRule[];
  min_dupe_size: number;
  include_hidden: boolean;
  ssd_threads: number;
  hdd_threads: number;
  find_dupes_after_scan: boolean;
  verify_before_trash: boolean;
  packages: string[];
  auto_rescan: boolean;
}

export type Progress =
  | {
      type: "walk";
      files: number;
      dirs: number;
      bytes: number;
      errors: number;
      expected_files: number;
      current: string;
      elapsed_ms: number;
    }
  | { type: "writing"; volume: string; files: number }
  | {
      type: "hash";
      phase: string;
      files_done: number;
      files_total: number;
      bytes_done: number;
      bytes_total: number;
      elapsed_ms: number;
    }
  | { type: "folders" };

export interface JobDone {
  kind: "scan" | "dupes";
  ok: boolean;
  error: string | null;
  report: any;
}

export interface ItemRef {
  kind: Kind;
  id: number;
}

export interface TrashOutcome {
  trashed: ItemRef[];
  failed: [ItemRef, string][];
  freed_bytes: number;
}

export const api = {
  overview: () => invoke<Overview>("overview"),
  summary: () => invoke<Summary>("summary"),
  onlineStatus: () => invoke<{ id: number; label: string; online: boolean }[]>("online_status"),
  mountedVolumes: () => invoke<MountedVolume[]>("mounted_volumes"),
  groups: (q: GroupQuery) => invoke<Group[]>("groups", { q }),
  exportDupes: (q: GroupQuery, path: string) => invoke<number>("export_dupes", { q, path }),
  exportSearch: (q: SearchQuery, path: string) => invoke<number>("export_search", { q, path }),
  folderDiff: (a: number, b: number) => invoke<FolderDiff>("folder_diff", { a, b }),
  history: (volumeId: number | null) => invoke<HistoryPoint[]>("history", { volumeId }),
  similarFolders: (min: number) => invoke<SimilarPair[]>("similar_folders", { min }),
  search: (q: SearchQuery) => invoke<SearchResult>("search", { q }),
  listDir: (dirId: number | null, volumeId: number | null) =>
    invoke<DirListing>("list_dir", { dirId, volumeId }),
  treemap: (dirId: number) => invoke<TreeNode[]>("treemap", { dirId }),
  fileList: (q: FileListQuery) => invoke<Item[]>("file_list", { q }),
  categories: (volumeId: number | null) => invoke<CategoryStat[]>("categories", { volumeId }),
  trash: (items: ItemRef[]) => invoke<TrashOutcome>("trash", { items }),
  reveal: (item: ItemRef) => invoke<void>("reveal", { item }),
  openItem: (item: ItemRef) => invoke<void>("open_item", { item }),
  forgetVolume: (id: number) => invoke<void>("forget_volume", { id }),
  getSettings: () => invoke<Settings>("get_settings"),
  defaultExcludes: () => invoke<ExcludeRule[]>("default_excludes"),
  saveSettings: (settings: Settings) => invoke<void>("save_settings", { settings }),
  indexInfo: () => invoke<{ path: string; size: number }>("index_info"),
  startup: () =>
    invoke<{ view: string | null; query: string | null; theme: string | null; scan: string | null }>("startup"),
  jobRunning: () => invoke<boolean>("job_running"),
  cancelJob: () => invoke<void>("cancel_job"),
  startScan: (roots: string[], findDupes?: boolean) =>
    invoke<void>("start_scan", { roots, findDupes: findDupes ?? null }),
  startDupes: () => invoke<void>("start_dupes"),
  startRescan: (volumeIds: number[] | null) => invoke<void>("start_rescan", { volumeIds }),
};
