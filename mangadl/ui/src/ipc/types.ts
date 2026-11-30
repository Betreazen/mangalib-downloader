// TS-зеркало Rust-DTO (спека S2 § 5.1). Поля — как их сериализует serde
// (snake_case); аргументы команд — camelCase (так их ждёт Tauri).
// Расхождения ловят ipc_contract.rs и прогон .exe.

export type SourceStatus = "verified" | "unverified" | "stub";

export interface SourceMeta {
  id: string;
  name: string;
  base_url: string;
  lang: string;
  can_download: boolean;
  status: SourceStatus;
  notes: string;
  /** Сайт целиком 18+ (D14). */
  adult: boolean;
}

export interface Bootstrap {
  mode: string;
  devtools: boolean;
  desktop: boolean;
  sources: SourceMeta[];
}

export interface SearchResult {
  source_id: string;
  manga_id: string;
  title: string;
  alt_titles: string[];
  url: string;
  cover: string;
  chapters_count: number | null;
  extra: unknown;
  adult?: boolean;
}

export interface SourceMatch {
  result: SearchResult;
  chapters_count: number | null;
}

export interface AggregatedTitle {
  key_title: string;
  matches: SourceMatch[];
}

export interface SourceFailure {
  source_id: string;
  message: string;
}

export interface SearchResponse {
  titles: AggregatedTitle[];
  errors: SourceFailure[];
}

export interface EnrichResponse {
  title: AggregatedTitle;
  errors: SourceFailure[];
}

export interface ChapterInfo {
  chapter_id: string;
  volume: string;
  number: string;
  name: string;
  team: string;
  branch_id: string | null;
  /** Платная и не куплена — выбрать нельзя (ядро: этап B S2; есть не у всех сайтов). */
  paid?: boolean;
}

export interface JobOpts {
  make_cbz_files: boolean;
  skip_existing: boolean;
}

export interface DownloadReport {
  manga_title: string;
  chapters_done: number;
  chapters_failed: number;
  chapters_locked: number;
  chapters_unreleased: number;
  chapters_skipped: number;
  errors: string[];
  output_dir: string;
  cancelled: boolean;
  /** Остановлено «Паузой» после текущей главы (D44/Q-S2-7). */
  paused: boolean;
  /** Сколько глав с конца списка не начато (стоп отменой или паузой). */
  chapters_remaining: number;
}

export interface DownloadProgress {
  message: string;
  chapters_done: number;
  chapters_total: number;
  pages_done: number;
  pages_total: number;
}

export interface LibraryTitle {
  dir: string;
  title: string;
  cover_url: string;
  cover_page: string | null;
  chapters: number;
  adult?: boolean | null;
}

export interface MangaMeta {
  version: number;
  /** Стабильный id тайтла v3 (S1): связь с аккаунтом и устройствами. */
  uid?: string;
  title: string;
  norm_title: string;
  sources: Record<string, string>;
  cover_url: string;
  chapter_sources: Record<string, string>;
  adult?: boolean;
}

// Все updated_at в формах v2 — unix-секунды (S1 переводит в мс на границе).
export interface Progress {
  chapter: string;
  page: number;
  updated_at: number;
}
export interface Bookmark {
  chapter: string;
  page: number;
  note: string;
  updated_at: number;
}
export interface ReaderPrefs {
  rtl: boolean;
  mirror: boolean;
  mode: string;
  /** "height" | "width" | "1:1"; пусто — по высоте (ядро: этап B S2). */
  zoom?: string;
  updated_at: number;
}

export interface TitleState {
  version: number;
  tracked: { value: boolean; updated_at: number } | null;
  progress: Progress | null;
  read: Record<string, { updated_at: number }>;
  bookmarks: Record<string, Bookmark>;
  reader: ReaderPrefs | null;
}

export interface ReaderChapter {
  dir: string;
  key: string;
  volume: string;
  number: string;
  pages: number;
  /** Сумма размеров страниц, байты (0 — не считали). */
  bytes: number;
}

export interface LibraryTitleDetail {
  meta: MangaMeta | null;
  state: TitleState;
  chapters: ReaderChapter[];
}

export interface ReaderPages {
  pages: string[];
  webtoon: boolean;
}

export interface TrackReport {
  dir: string;
  title: string;
  new_chapters: number;
  downloaded: number;
  errors: string[];
}

export interface TrackerStatus {
  running: boolean;
  /** unix-секунды */
  last_run: number | null;
  reports: TrackReport[];
}

export interface RestoreJob {
  source_id: string;
  manga_id: string;
  title: string;
  cover_url: string;
  chapters: ChapterInfo[];
}

export interface RestorePlan {
  jobs: RestoreJob[];
  errors: string[];
}

export interface SiteScore {
  rating10: number;
  votes: number;
  url: string;
}

export interface TopEntry {
  title: string;
  norm_title: string;
  cover: string;
  score: number;
  votes: number;
  sites: Record<string, SiteScore>;
  adult?: boolean;
}

export interface TopCache {
  version: number;
  updated_at: number;
  entries: TopEntry[];
  errors: string[];
}

/** Состояние обновлений (S4, Tauri updater). */
export interface UpdateStatus {
  current: string;
  available?: string | null;
  notes?: string | null;
  /** unix-секунды */
  checked_at?: number | null;
  error?: string | null;
  /** false — сборка без ключа/адреса обновлений */
  configured: boolean;
}

// ---- devtools ----

export interface SiteTestReport {
  source_id: string;
  error: string | null;
  steps: { name: string; ms: number; ok: boolean; detail: string }[];
  titles_found: number;
  chapters_found: number;
  pages_found: number;
  detected_format: string | null;
  branches: string[];
  sample_page_urls: string[];
  first_page_preview_b64: string | null;
}

export interface DoctorRow {
  id: string;
  status: string;
  ms: number;
  skipped: boolean;
  ok: boolean;
  verified_failure: boolean;
  message: string;
}

// ---- S1 (план S1, «Формы IPC S1») ----

export interface AuthStatus {
  signed_in: boolean;
  user: { id: string; nick: string | null } | null;
  nick: string | null;
  /** null до первого синка */
  email: string | null;
  server: string;
  /** мс */
  last_sync: number | null;
  pending: number;
  /** откуда адрес сервера — диагностика релиза */
  server_source: "env" | "built" | "default";
  /** в сборке есть Google client ID */
  google_configured: boolean;
}

export interface AuthDone {
  ok: boolean;
  error: string | null;
  needs_nick: boolean;
}

export interface SyncDone {
  pulled: number;
  pushed: number;
  error: string | null;
}

export interface ImportSummary {
  titles: number;
  read: number;
  bookmarks: number;
  logins: number;
  settings: number;
  tracked: number;
  /** source_id сайтов с логином */
  sites: string[];
  path: string;
  /** мс, последний запуск v2 */
  last_used_ms: number | null;
}

export type TokenOrigin = "personal" | "master" | "none";

/** Состояние входа на сайт (D65): login_check / событие login://state. */
export type LoginStateKind = "valid" | "expired" | "missing" | "not_needed" | "unknown";

export interface LoginRow {
  source_id: string;
  state: LoginStateKind;
  /** Имя аккаунта на сайте (valid), если сайт его отдал. */
  account?: string;
  /** Почему не проверилось (unknown). */
  reason?: string;
  /** Когда проверяли, unix-мс. */
  checked_at: number;
}

export type HistoryKind = "search" | "recent";

export interface HistoryItem<V = Record<string, unknown>> {
  key: string;
  value: V;
  /** мс */
  updated_at: number;
}

/** Значение записи `recent`: пишет сам фронт при открытии тайтла. */
export interface RecentValue {
  title: string;
  cover_url: string;
  source_id: string;
  manga_id: string;
  /** Глав у лучшего источника на момент просмотра. */
  chapters?: number;
  adult?: boolean;
}

export interface SyncedSettings {
  theme?: "dark" | "light";
  makeCbz?: boolean;
  skipExisting?: boolean;
  trackerHours?: number;
  adult?: boolean;
  reports?: boolean;
}

// ---- S4: устройства, инвентарь, автоскачка, удалённые команды (S4-03) ----

/** Строка «Мои устройства»; last_seen/created_at — мс. */
export interface DeviceView {
  id: string;
  name: string;
  platform: string;
  app_version: string;
  created_at: number;
  last_seen: number;
  current: boolean;
  this_device: boolean;
  chapters: number;
}

/** Главы тайтла на устройстве: label — «гл. 1–2». */
export interface InvEntry {
  device_id: string;
  this_device: boolean;
  count: number;
  label: string;
  /** Из записи title того же uid (S4); пусто, если записи нет. */
  title?: string;
  cover_url?: string;
}

export interface InvDetail extends InvEntry {
  /** Отрезки номеров глав [с, по] — полосы «Где лежит». */
  segments: [number, number][];
  /** Канонические ключи «том-номер». */
  keys: string[];
}

export type AutoMode = "all" | "selected" | "notify";

export type Select = { kind: "all" } | { kind: "from"; chapter: string } | { kind: "keys"; keys: string[] };

export interface RemoteCommand {
  target: string;
  from: string;
  uid: string;
  title: string;
  cover_url: string;
  source_id: string;
  manga_id: string;
  branch_id?: string | null;
  select: Select;
  created_at: number;
}

export type CommandState = "accepted" | "done" | "failed" | "cancelled" | "expired";

export interface CommandStatus {
  state: CommandState;
  done?: number;
  failed?: number;
  locked?: number;
  error?: string;
  at: number;
}

export interface Incoming {
  id: string;
  command: RemoteCommand;
}

export interface Sent extends Incoming {
  status: CommandStatus | null;
}

/** Итог автоскачки по тайтлу (событие tracker://auto). */
export interface AutoOutcome {
  uid: string;
  title: string;
  action: "download" | "notify";
  count: number;
}

// ---- S1 (D60): тайтлы аккаунта без папки на этом устройстве ----

/** Тайтл аккаунта, у которого нет папки в outputRoot (titles_without_dir). */
export interface NoDirTitle {
  uid: string;
  title: string;
  cover_url: string;
  adult?: boolean;
  tracked: boolean;
  progress: Progress | null;
  /** Последняя правка тайтла, мс (список — новые сначала). */
  updated_at: number;
}

/** state_by_uid: состояние тайтла из аккаунта, без папки. */
export interface UidState {
  uid: string;
  meta: { title: string; cover_url: string; adult?: boolean; sources: Record<string, string> } | null;
  state: TitleState;
}

// ---- предварительно: команды пока нет ----

/** Строка «Вышли новые главы» (вид, собранный фронтом). */
export interface FeedItem {
  dir: string;
  title: string;
  cover_url: string;
  source_id: string;
  /** «+2 главы» */
  chapters_label: string;
  status: "downloaded" | "pending" | "notify";
  adult?: boolean;
}

/** Описание тайтла с сайта (метода в ядре пока нет). */
export interface TitleDetails {
  genres: string[];
  status: string;
  author: string;
  description: string;
}

// ---- перенос библиотеки при смене папки (library_move) ----

/** library_move_plan: что переедет и хватит ли места. */
export interface MovePlan {
  titles: number;
  files: number;
  bytes: number;
  /** Нужно копирование (другой диск или слияние) — тогда важно место. */
  needs_copy: boolean;
  free_bytes: number | null;
}

/** Событие library://move. */
export interface MoveProgress {
  done_bytes: number;
  total_bytes: number;
  done_files: number;
  total_files: number;
  /** Текущий файл от Library/ (пусто — rename/финал). */
  current: string;
}

/** Итог library_move. */
export interface MoveReport {
  renamed: boolean;
  titles: number;
  files: number;
  bytes: number;
  skipped: number;
  /** Файлы другого размера в новом месте — не перезаписаны. */
  conflicts: string[];
  /** Папки тайтлов, оставшиеся на старом месте из-за конфликтов. */
  kept: string[];
  cleanup_errors: string[];
}
