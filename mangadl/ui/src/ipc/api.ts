// Единственная точка входа в IPC (спека S2 § 5). Экраны зовут только `call`/
// `on` отсюда и хуки queries.ts — никогда invoke напрямую.
import type * as T from "./types";

/** Команда → [аргументы (camelCase, как ждёт Tauri), ответ]. */
export interface Commands {
  // v2
  app_bootstrap: [void, T.Bootstrap];
  default_output_dir: [void, string];
  pick_output_dir: [void, string | null];
  /** Свободное место на диске папки, байты (S2-07). */
  disk_free: [{ path: string }, number];
  search_all: [{ query: string; sourceIds: string[] | null }, T.SearchResponse];
  enrich_title: [{ title: T.AggregatedTitle }, T.EnrichResponse];
  get_chapters: [{ sourceId: string; mangaId: string }, T.ChapterInfo[]];
  download_chapters: [
    {
      sourceId: string;
      mangaId: string;
      mangaTitle: string;
      cover: string | null;
      chapters: T.ChapterInfo[];
      outputRoot: string;
      opts: T.JobOpts;
      adult: boolean | null;
    },
    T.DownloadReport,
  ];
  cancel_download: [void, null];
  /** Остановиться после текущей главы (D44/Q-S2-7). */
  pause_download: [void, null];
  library_list: [{ outputRoot: string }, T.LibraryTitle[]];
  library_title: [{ outputRoot: string; dir: string }, T.LibraryTitleDetail];
  /** D65 п.3: папка тайтла с диска; состояние аккаунта не трогает. */
  library_delete_title: [{ outputRoot: string; dir: string }, null];
  /** План переноса Library/ в новую папку вывода (диалог подтверждения). */
  library_move_plan: [{ from: string; to: string }, T.MovePlan];
  /** Перенос Library/ (rename или копия со сверкой); прогресс — library://move. */
  library_move: [{ from: string; to: string }, T.MoveReport];
  reader_pages: [{ outputRoot: string; dir: string; chapterDir: string }, T.ReaderPages];
  state_get: [{ outputRoot: string; dir: string }, T.TitleState];
  state_patch: [{ outputRoot: string; dir: string; patch: Partial<T.TitleState> }, T.TitleState];
  remove_bookmark: [{ outputRoot: string; dir: string; key: string }, T.TitleState];
  tracker_check_now: [{ outputRoot: string }, T.TrackReport[]];
  tracker_status: [void, T.TrackerStatus];
  plan_restore: [{ outputRoot: string; dir: string }, T.RestorePlan];
  top_get: [void, T.TopCache | null];
  top_refresh: [void, T.TopCache];
  list_tokens: [void, string[]];
  save_token: [{ sourceId: string; token: string }, null];
  clear_token: [{ sourceId: string }, null];
  login_sources: [void, string[]];
  open_login: [{ sourceId: string }, null];
  /** Проверить входы сейчас (без sources — все сайты); ответ — весь кэш. */
  login_check: [{ sources?: string[] }, T.LoginRow[]];
  /** Последние результаты проверки без сети. */
  login_states: [void, T.LoginRow[]];
  // devtools (QA-панель, только сборка с фичей devtools)
  dev_run_site_test: [{ sourceId: string; query: string; useToken: boolean; opts: { stop_after: string; preview: boolean } }, T.SiteTestReport];
  dev_record: [{ sourceId: string; query: string; useToken: boolean }, { report: T.SiteTestReport; saved: string[]; error: string | null }];
  dev_doctor: [void, T.DoctorRow[]];
  // S1
  auth_status: [void, T.AuthStatus];
  auth_login: [void, null];
  auth_cancel: [void, null];
  auth_logout: [{ force: boolean }, null];
  set_nick: [{ nick: string }, string];
  nick_check: [{ nick: string }, { available: boolean; error: string | null }];
  history_clear: [{ kind: T.HistoryKind }, number];
  token_sources: [void, { source_id: string; origin: T.TokenOrigin; device_local?: boolean }[]];
  sync_now: [void, null];
  set_output_root: [{ outputRoot: string }, null];
  import_v2_scan: [{ outputRoot: string; settings: object | null }, T.ImportSummary];
  import_v2_apply: [{ outputRoot: string; settings: object | null }, T.ImportSummary];
  import_v2_file: [{ outputRoot: string }, T.ImportSummary | null];
  history_push: [{ kind: T.HistoryKind; key: string; value: object }, null];
  history_list: [{ kind: T.HistoryKind }, T.HistoryItem[]];
  // Удалить запрос / очистить историю (без key) — S1-05.
  history_remove: [{ kind: T.HistoryKind; key?: string }, null];
  settings_get: [void, T.SyncedSettings];
  settings_patch: [{ patch: T.SyncedSettings }, T.SyncedSettings];
  // S1 (D60): состояние тайтла по uid — для тайтлов без папки на этом ПК
  state_by_uid: [{ uid: string }, T.UidState];
  titles_without_dir: [{ outputRoot: string }, T.NoDirTitle[]];
  state_patch_uid: [{ uid: string; patch: Partial<T.TitleState> }, T.TitleState];
  remove_bookmark_uid: [{ uid: string; key: string }, T.TitleState];
  /** «Убрать из Моё» — тайтл и его прогресс/закладки удаляются из аккаунта на всех устройствах. */
  title_forget: [{ uid: string }, null];
  // S4-03: устройства, инвентарь, автоскачка, удалённые команды
  devices_list: [void, T.DeviceView[]];
  device_revoke: [{ id: string }, null];
  inventory_all: [void, Record<string, T.InvEntry[]>];
  inventory_title: [{ uid: string }, T.InvDetail[]];
  autodl_rule_get: [void, T.AutoMode];
  autodl_rule_set: [{ mode: T.AutoMode }, null];
  autodl_title_get: [{ uid: string }, boolean | null];
  autodl_title_set: [{ uid: string; on: boolean | null }, null];
  remote_download: [
    { target: string; job: { uid: string; title: string; cover_url?: string; source_id: string; manga_id: string; branch_id?: string | null; select: T.Select } },
    string,
  ];
  remote_commands_sent: [{ uid?: string }, T.Sent[]];
  remote_command_cancel: [{ id: string }, null];
  remote_commands_pending: [void, T.Incoming[]];
  remote_command_report: [
    { id: string; report: { state: "done" | "failed" | "cancelled"; done?: number; failed?: number; locked?: number; error?: string } },
    null,
  ];
  // S4: трей, автозапуск, уведомления, обновления (отчёт S4-02).
  tray_get: [void, boolean];
  tray_set: [{ enabled: boolean }, null];
  tray_status: [{ text: string }, null];
  autostart_get: [void, boolean];
  autostart_set: [{ enabled: boolean }, null];
  notify_show: [{ note: { title: string; body: string; route?: string } }, null];
  /** Телефон: маршрут нажатого уведомления, пока фронт ещё не слушал (S5); ПК — null. */
  notify_take_route: [void, string | null];
  update_status: [void, T.UpdateStatus];
  update_check: [void, T.UpdateStatus];
  update_install: [void, null];
  // Описание тайтла: жанры, статус, автор — у ядра v2 такого метода нет.
  title_details: [{ sourceId: string; mangaId: string }, T.TitleDetails];
}

export interface Events {
  "download://progress": T.DownloadProgress;
  "tracker://done": T.TrackReport[];
  "token://captured": string;
  "login://state": T.LoginRow[];
  "auth://done": T.AuthDone;
  "sync://done": T.SyncDone;
  /** Ник сменили на другом устройстве; auth_status.nick уже новый (S1-05). */
  "auth://nick": string;
  "tray://check-now": unknown;
  /** "title:<uid>" | "about" | свой маршрут "/…" (notify_show фронта) | null */
  "notify://open": { route: string | null };
  "remote://command": T.Incoming;
  "remote://cancel": { id: string };
  "remote://state": T.Sent;
  "tracker://auto": T.AutoOutcome[];
  "update://available": { version: string };
  "update://progress": { downloaded: number; total?: number };
  "library://move": T.MoveProgress;
}

export type Cmd = keyof Commands;
export type Args<K extends Cmd> = Commands[K][0];
export type Ret<K extends Cmd> = Commands[K][1];

export interface Adapter {
  call<K extends Cmd>(cmd: K, args: Args<K>): Promise<Ret<K>>;
  on<E extends keyof Events>(event: E, fn: (payload: Events[E]) => void): () => void;
  /** Есть ли команда у бэкенда (для блоков S3/S4, § 5.4). */
  has(cmd: Cmd): boolean;
}

// Фейк подключается только в режиме `--mode fake`: в прод-сборку он не попадает.
const adapter: Adapter =
  import.meta.env.VITE_IPC === "fake"
    ? (await import("./fake")).fakeAdapter
    : (await import("./tauri")).tauriAdapter;

export const call = <K extends Cmd>(cmd: K, ...args: Args<K> extends void ? [] : [Args<K>]) =>
  adapter.call(cmd, args[0] as Args<K>);
export const on = adapter.on.bind(adapter);
export const has = adapter.has.bind(adapter);
