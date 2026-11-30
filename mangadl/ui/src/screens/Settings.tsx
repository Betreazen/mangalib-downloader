// Настройки (UI-SPEC § 5, макеты SettingsAccount/SettingsContent): слева
// подразделы, справа кадры. Синхронизируемое — settings_patch (S1), папка —
// на устройстве. Устройства и правило автоскачки — IPC S4-03.
import { useQuery } from "@tanstack/react-query";
import { getVersion } from "@tauri-apps/api/app";
import clsx from "clsx";
import { Dialog } from "radix-ui";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { toast } from "sonner";
import { Link, useLocation, useRoute } from "wouter";
import { queryClient } from "../app/runtime";
import { MoveBar, moveLabel, moveLibrary, useMove } from "../app/libraryMove";
import { Avatar } from "../components/Avatar";
import { Button } from "../components/Button";
import { Chip } from "../components/Chip";
import { Switch } from "../components/Switch";
import { TrayAutostart } from "../components/TrayAutostart";
import { call, has, on } from "../ipc/api";
import { useAuth, useAutoRule, useBootstrap, useDevices, useOutputRoot, usePatchSettings, usePhone, useSettings } from "../ipc/queries";
import type { AuthStatus, AutoMode, DeviceView, LoginRow, MovePlan } from "../ipc/types";
import { ago, plural, size } from "../lib/format";
import { device } from "../state/device";
import { NICK_RE } from "./onboarding/Onboarding";

const SECTIONS = [
  ["account", "Аккаунт и устройства"],
  ["sites", "Сайты и 18+"],
  ["download", "Скачивание"],
  ["reader", "Читалка"],
  ["privacy", "Приватность"],
  ["about", "О программе"],
] as const;

export function Settings() {
  const [, params] = useRoute("/settings/:section");
  const section = params?.section ?? "account";
  return (
    <div className="px-9 pt-7 pb-9 mob:px-4 mob:pt-4">
      <div className="grid grid-cols-[220px_minmax(0,1fr)] gap-8 max-lg:grid-cols-1 mob:gap-5">
        {/* Телефон: подразделы — чипами в несколько строк, а не столбиком на полэкрана. */}
        <nav aria-label="Подразделы настроек" className="flex flex-col gap-1 mob:flex-row mob:flex-wrap mob:gap-1.5">
          <h1 className="font-display m-0 mb-5 text-[34px] leading-none font-normal mob:mb-2 mob:basis-full mob:text-[28px]">Настройки</h1>
          {SECTIONS.map(([id, label]) => (
            <Link
              key={id}
              href={`/settings/${id}`}
              aria-current={id === section ? "page" : undefined}
              className={clsx(
                "border-l-2 px-3 py-2 text-[14px] font-medium no-underline mob:flex mob:min-h-11 mob:items-center mob:border-2 mob:py-1.5 mob:text-[13px]",
                id === section ? "border-accent-2 bg-panel font-semibold text-fg" : "border-transparent text-fg-2 mob:border-rule-soft",
              )}
            >
              {label}
            </Link>
          ))}
        </nav>
        <div className="flex max-w-[760px] flex-col gap-5">
          {section === "account" && <Account />}
          {section === "sites" && <Sites />}
          {section === "download" && <Download />}
          {section === "reader" && <ReaderPrefs />}
          {section === "privacy" && <Privacy />}
          {section === "about" && <About />}
        </div>
      </div>
    </div>
  );
}

/** Группа настроек. Рамка-кадр — только у значимых объектов (UI-SPEC § 1):
 * профиль и синк в «Аккаунте»; остальные подразделы плоские, как в макете. */
function Card({ title, action, children, accent, framed }: { title: string; action?: ReactNode; children: ReactNode; accent?: boolean; framed?: boolean }) {
  return (
    <section className={clsx("flex flex-col gap-3", framed ? "border-2 border-rule bg-panel p-5 mob:p-4" : "border-t-2 border-rule pt-3", accent && "shadow-[6px_6px_0_var(--accent-2)] mob:shadow-[4px_4px_0_var(--accent-2)]")}>
      {/* Телефон: длинное действие («Синхронизировать сейчас») уходит под заголовок, а не за край. */}
      <div className="flex items-center justify-between gap-3 mob:flex-wrap mob:gap-2">
        <h2 className="eyebrow m-0">{title}</h2>
        {action}
      </div>
      {children}
    </section>
  );
}

/** Кнопки Настроек на телефоне: тач-цель 44 px, но без ПК-полей (UI-SPEC § 3). */
const TAP = "mob:min-h-11 mob:px-3.5 mob:py-1.5 mob:text-[13px]";

function Row({ title, hint, children }: { title: string; hint?: string; children: ReactNode }) {
  return (
    // Телефон: подпись с basis 0 — короткое действие (кнопка, переключатель)
    // остаётся справа, длинное переносится строкой ниже; длинные значения
    // (имя устройства, путь, URL) рвутся где угодно, а не распирают строку.
    <div className="flex items-center justify-between gap-4 border-t border-rule-soft pt-3 first:border-t-0 first:pt-0 mob:flex-wrap mob:gap-x-3 mob:gap-y-2">
      <span className="flex min-w-0 flex-col [overflow-wrap:anywhere] mob:min-w-[50%] mob:flex-1 mob:basis-0">
        <b className="text-[14px]">{title}</b>
        {hint && <span className="text-[12px] text-dim">{hint}</span>}
      </span>
      {children}
    </div>
  );
}

/** k***@gmail.com: первая буква и домен (почту целиком видит только админ). */
export const maskEmail = (e: string) => e.replace(/^(.)[^@]*(@.*)$/, "$1***$2");

function Account() {
  const auth = useAuth();
  const [, navigate] = useLocation();
  const a = auth.data;
  const phone = usePhone();
  const [editing, setEditing] = useState(false);
  const [nick, setNick] = useState("");
  const [unsynced, setUnsynced] = useState<number | null>(null);

  // Тост — только на ручное «Синхронизировать сейчас»: фоновый синк (D16)
  // шлёт sync://done сам, и тосты на каждое событие копились стопкой (D65).
  const manualSync = useRef(false);
  useEffect(
    () =>
      on("sync://done", (d) => {
        if (!manualSync.current) return;
        manualSync.current = false;
        if (d.error) toast.error(d.error === "offline" ? "Нет связи с сервером — изменения подождут" : d.error);
        else toast(`Синхронизировано: получено ${d.pulled}, отправлено ${d.pushed}`);
      }),
    [],
  );
  const syncNow = () => {
    manualSync.current = true;
    void call("sync_now").catch((e: unknown) => {
      manualSync.current = false;
      toast.error(String(e));
    });
  };

  const saveNick = async () => {
    if (!NICK_RE.test(nick)) return toast.error("3–24 символа: буквы, цифры и _");
    try {
      await call("set_nick", { nick });
      setEditing(false);
      void queryClient.invalidateQueries({ queryKey: ["auth"] });
    } catch (e) {
      toast.error(String(e));
    }
  };
  const logout = async (force: boolean) => {
    try {
      await call("auth_logout", { force });
    } catch (e) {
      const m = /^unsynced:(\d+)/.exec(String(e));
      if (m) return setUnsynced(Number(m[1]));
      // Сбой после стирания сессии (или повторный «Выйти»): вход уже снят —
      // решает auth_status ниже, а не текст ошибки.
      toast.error(String(e));
    }
    setUnsynced(null);
    // Гейт входа (Shell) смотрит на ["auth"]: перечитываем его сразу.
    await queryClient.refetchQueries({ queryKey: ["auth"] });
    if (!queryClient.getQueryData<AuthStatus>(["auth"])?.signed_in) navigate("/welcome/login");
  };
  const importFile = async () => {
    try {
      const r = await call("import_v2_file", { outputRoot: device.getState().outputRoot });
      if (r) toast(`Перенесено: ${r.titles} тайтлов, ${r.read} глав, ${r.bookmarks} закладок`);
    } catch (e) {
      toast.error(String(e));
    }
  };

  return (
    <>
      <Card title="Профиль" accent framed>
        {/* Телефон: «Сменить ник» — строкой под именем (сбоку тексту оставалось ~90 px). */}
        <div className="flex items-center gap-4 mob:flex-wrap mob:gap-x-3 mob:gap-y-3">
          <Avatar nick={a?.nick ?? "?"} size={56} />
          <div className="flex min-w-0 flex-1 flex-col [overflow-wrap:anywhere]">
            {editing ? (
              <span className="flex flex-wrap gap-2">
                <input value={nick} onChange={(e) => setNick(e.target.value)} aria-label="Новый ник" maxLength={24} autoFocus className="min-w-0 border-2 border-rule bg-bg-deep px-2 py-1 text-fg mob:min-h-11 mob:w-full" />
                <Button size="sm" variant="primary" className={TAP} onClick={() => void saveNick()}>
                  Сохранить
                </Button>
                <Button size="sm" className={TAP} onClick={() => setEditing(false)}>
                  Отмена
                </Button>
              </span>
            ) : (
              <b className="text-[18px]">{a?.nick}</b>
            )}
            <span className="text-[13px] text-dim">вход через Google{a?.email && ` · ${maskEmail(a.email)}`}</span>
          </div>
          {!editing && (
            <Button
              className={clsx(TAP, "mob:w-full")}
              onClick={() => {
                setNick(a?.nick ?? "");
                setEditing(true);
              }}
            >
              Сменить ник
            </Button>
          )}
        </div>
      </Card>

      <Theme />

      <Card
        title="Синхронизация"
        framed
        action={
          <Button className={clsx(TAP, "whitespace-nowrap mob:w-full")} onClick={syncNow}>
            Синхронизировать сейчас
          </Button>
        }
      >
        <div className="grid grid-cols-2 gap-3 mob:gap-2">
          <div className="flex min-w-0 flex-col border-2 border-rule-soft p-3 mob:p-2.5">
            <b className="font-display text-[22px] font-normal mob:text-[17px]">{a?.last_sync ? ago(a.last_sync) : "ещё не было"}</b>
            <span className="eyebrow">последний обмен</span>
          </div>
          <div className="flex min-w-0 flex-col border-2 border-rule-soft p-3 mob:p-2.5">
            <b className={clsx("font-display text-[22px] font-normal mob:text-[17px]", (a?.pending ?? 0) > 0 && "text-warn")}>{a?.pending ?? 0}</b>
            <span className="eyebrow">ждут отправки</span>
          </div>
        </div>
        <span className="num text-[12px] [overflow-wrap:anywhere] text-dim">сервер: {a?.server}</span>
      </Card>

      <Devices />

      {/* v2 была только на ПК, а файлы на телефоне не выбрать (bootstrap.desktop). */}
      {!phone && (
        <Card title="Импорт из v2" framed>
          <Row title="Старая библиотека" hint="Найти библиотеку v2 в папке и перенести прогресс, закладки, входы">
            <Button onClick={() => navigate("/welcome/import")}>Найти…</Button>
          </Row>
          <Row title="Файл экспорта" hint="mangadl-state.json из прошлой версии">
            <Button onClick={() => void importFile()}>Выбрать файл…</Button>
          </Row>
        </Card>
      )}

      <section className="flex items-center justify-between gap-4 border-2 border-crit/60 p-5 mob:gap-3 mob:p-4">
        <span className="flex min-w-0 flex-col">
          <b>Выйти из аккаунта</b>
          <span className="text-[13px] text-dim">прогресс останется на сервере, скачанная манга — на {phone ? "телефоне" : "диске"}</span>
        </span>
        <Button variant="danger" className={TAP} onClick={() => void logout(false)}>
          Выйти
        </Button>
      </section>

      <Dialog.Root open={unsynced != null} onOpenChange={(o) => !o && setUnsynced(null)}>
        <Dialog.Portal>
          <Dialog.Overlay className="fixed inset-0 z-40 bg-black/60" />
          <Dialog.Content className="fixed top-1/3 left-1/2 z-50 flex w-[440px] mob:w-[calc(100%-32px)] -translate-x-1/2 flex-col gap-4 border-2 border-rule bg-panel p-6 shadow-[6px_6px_0_var(--crit)]">
            <Dialog.Title className="font-display m-0 text-[22px] font-normal">Нет связи с сервером</Dialog.Title>
            <Dialog.Description className="m-0 text-fg-2">
              {unsynced} несинхронизированных изменений пропадут, если выйти сейчас.
            </Dialog.Description>
            <div className="flex justify-end gap-2.5">
              <Button onClick={() => setUnsynced(null)}>Остаться</Button>
              <Button variant="danger" onClick={() => void logout(true)}>
                Всё равно выйти
              </Button>
            </div>
          </Dialog.Content>
        </Dialog.Portal>
      </Dialog.Root>
    </>
  );
}

const OS = (p: string) => ({ windows: "Windows", android: "Android", macos: "macOS", linux: "Linux", ios: "iOS" })[p.toLowerCase()] ?? p;

/** Мои устройства (S4): ОС, версия, когда был, сколько глав, «Выйти на нём». */
function Devices() {
  const list = useDevices(true);
  const revoke = async (d: DeviceView) => {
    try {
      await call("device_revoke", { id: d.id });
      toast(`«${d.name}» выйдет из аккаунта при следующей связи`);
      void queryClient.invalidateQueries({ queryKey: ["s4"] });
    } catch (e) {
      toast.error(String(e));
    }
  };
  if (!list.data?.length) return null;
  return (
    <Card title="Мои устройства" framed>
      {list.data.map((d) => (
        <Row
          key={d.id}
          title={d.name}
          hint={[OS(d.platform), d.app_version && `v${d.app_version}`, !d.this_device && `был ${ago(d.last_seen)}`, `${d.chapters.toLocaleString("ru-RU")} глав`].filter(Boolean).join(" · ")}
        >
          {d.this_device ? <Chip tone="ok">сейчас</Chip> : <Button className={TAP} onClick={() => void revoke(d)}>Выйти на нём</Button>}
        </Row>
      ))}
    </Card>
  );
}

/** Тема (v2: «◐ Тушь / ◑ Бумага» в настройках) — синхронизируется (S1 setting theme). */
function Theme() {
  const theme = useSettings().data?.theme ?? "dark";
  const patch = usePatchSettings();
  return (
    <Card title="Оформление">
      <div role="radiogroup" aria-label="Тема" className="flex gap-2">
        {([["dark", "Тушь"], ["light", "Бумага"]] as const).map(([id, label]) => (
          <button
            key={id}
            type="button"
            role="radio"
            aria-checked={theme === id}
            onClick={() => patch.mutate({ theme: id })}
            className={clsx("cursor-pointer border-2 px-4 py-2 text-[14px] font-semibold mob:min-h-11", theme === id ? "border-rule bg-fg text-bg" : "border-rule-soft text-fg-2")}
          >
            {label}
          </button>
        ))}
      </div>
    </Card>
  );
}

function Sites() {
  const boot = useBootstrap();
  const adult = useSettings().data?.adult ?? false;
  const patch = usePatchSettings();
  // Откуда эффективный токен (S1): личный / общий мастер-аккаунт админа / нет.
  const tokens = useQuery({ queryKey: ["tokens"], queryFn: () => call("token_sources") });
  const logins = useQuery({ queryKey: ["login-sources"], queryFn: () => call("login_sources") });
  // Состояние входа по сайтам (D65): кэш устройства, обновляется событием.
  const states = useQuery({ queryKey: ["login-states"], queryFn: () => call("login_states") });
  const [checking, setChecking] = useState(false);

  useEffect(
    () =>
      on("token://captured", (id) => {
        toast(`${boot.data?.sources.find((s) => s.id === id)?.name ?? id}: вход сохранён`);
        void queryClient.invalidateQueries({ queryKey: ["tokens"] });
      }),
    [boot.data],
  );
  useEffect(() => on("login://state", (rows) => queryClient.setQueryData(["login-states"], (old: LoginRow[] | undefined) => mergeRows(old, rows))), []);
  const checkNow = () => {
    setChecking(true);
    void call("login_check", {})
      .then((rows) => queryClient.setQueryData(["login-states"], (old: LoginRow[] | undefined) => mergeRows(old, rows)))
      .catch((e: unknown) => toast.error(String(e)))
      .finally(() => setChecking(false));
  };
  // Первый запуск: ещё ни одной проверки — проверяем сразу, не ждём фоновую.
  const neverChecked = states.data != null && states.data.every((r) => r.checked_at === 0);
  useEffect(() => {
    if (neverChecked) checkNow();
  }, [neverChecked]);
  const refresh = () => void queryClient.invalidateQueries({ queryKey: ["tokens"] });
  const sources = (boot.data?.sources ?? []).filter((s) => adult || !s.adult);
  const origin = new Map((tokens.data ?? []).map((t) => [t.source_id, t.origin]));
  const state = new Map((states.data ?? []).map((r) => [r.source_id, r]));
  const master = new Set([...origin].filter(([, o]) => o === "master").map(([id]) => id));
  // Сайты с ротирующейся сессией (ReadManga): вход не синкается между устройствами.
  const local = new Set((tokens.data ?? []).filter((t) => t.device_local).map((t) => t.source_id));
  const canLogin = new Set(logins.data ?? []);
  // Сайтам без входа токен не нужен — они в общей строке, даже если токен лежит.
  const needs = sources.filter((s) => state.get(s.id)?.state !== "not_needed");
  const free = sources.filter((s) => !needs.includes(s));
  const have = new Set([...origin].filter(([id, o]) => o === "personal" && needs.some((s) => s.id === id)).map(([id]) => id));
  const lastCheck = Math.max(0, ...(states.data ?? []).map((r) => r.checked_at));

  return (
    <>
      <Card title="Взрослый контент">
        <Row title="Показывать 18+" hint="Выключено: HentaiLib и YaoiLib не ищутся, тайтлы с меткой скрыты. Файлы на диске не трогаются">
          <Switch checked={adult} onChange={(v) => patch.mutate({ adult: v })} label="Показывать 18+" hideLabel />
        </Row>
      </Card>
      <Card
        title="Входы на сайты"
        action={
          <span className="flex items-center gap-3 text-[12px] text-dim">
            {lastCheck > 0 && <span>проверено {ago(lastCheck)}</span>}
            <Button size="sm" className={TAP} disabled={checking} onClick={checkNow}>
              {checking ? "Проверяю…" : "Проверить входы"}
            </Button>
          </span>
        }
      >
        {needs.map((s) => {
          const row = state.get(s.id);
          const expired = row?.state === "expired";
          const mine = have.has(s.id);
          const hint = [
            row?.state === "valid" && row.account ? `аккаунт ${row.account}` : null,
            row?.state === "unknown" && row.checked_at > 0 ? row.reason : null,
            mine ? "твой вход" : master.has(s.id) ? "общий аккаунт администратора" : "без входа часть глав не качается",
            local.has(s.id) ? "вход только на этом устройстве" : null,
          ]
            .filter(Boolean)
            .join(" · ");
          return (
            <Row key={s.id} title={s.name} hint={hint}>
              <span className="flex flex-wrap items-center justify-end gap-2">
                <LoginChip row={row} />
                {mine ? <Chip>личный</Chip> : master.has(s.id) && <Chip tone="m">общий</Chip>}
                {canLogin.has(s.id) && (
                  <Button size="sm" className={TAP} variant={expired ? "primary" : "secondary"} onClick={() => void call("open_login", { sourceId: s.id })}>
                    {expired ? "Войти заново" : mine ? "Перевойти" : master.has(s.id) ? "Войти своим" : "Войти"}
                  </Button>
                )}
                {mine && (
                  <Button size="sm" className={TAP} onClick={() => void call("clear_token", { sourceId: s.id }).then(refresh)}>
                    Выйти
                  </Button>
                )}
              </span>
            </Row>
          );
        })}
        {free.length > 0 && <p className="m-0 text-[13px] text-dim">{free.map((s) => s.name).join(", ")} — вход не нужен</p>}
        <ManualToken sources={sources.filter((s) => s.status !== "stub")} onSaved={refresh} />
      </Card>
    </>
  );
}

/** Свежие строки login_check/login://state поверх старых (по source_id). */
function mergeRows(old: LoginRow[] | undefined, rows: LoginRow[]): LoginRow[] {
  const fresh = new Map(rows.map((r) => [r.source_id, r]));
  const kept = (old ?? []).filter((r) => !fresh.has(r.source_id));
  return [...kept, ...rows];
}

/** Метка состояния входа (D65): действует / истёк / нет входа / не проверено. */
function LoginChip({ row }: { row: LoginRow | undefined }) {
  switch (row?.state) {
    case "valid":
      return <Chip tone="ok">вход действует</Chip>;
    case "expired":
      return <Chip tone="lock">вход истёк</Chip>;
    case "missing":
      return <Chip>нет входа</Chip>;
    default:
      return <Chip className="opacity-70">не проверено</Chip>;
  }
}

/** Ручной ввод токена (v2: Settings.svelte «Ручной ввод токена»). */
function ManualToken({ sources, onSaved }: { sources: { id: string; name: string }[]; onSaved: () => void }) {
  const [sid, setSid] = useState("");
  const [tok, setTok] = useState("");
  return (
    <details className="text-[13px]">
      <summary className="cursor-pointer text-link">Вставить токен вручную</summary>
      <form
        className="mt-2 flex flex-wrap gap-2"
        onSubmit={(e) => {
          e.preventDefault();
          if (!sid || !tok.trim()) return;
          void call("save_token", { sourceId: sid, token: tok.trim() }).then(() => {
            setTok("");
            onSaved();
            toast("Токен сохранён");
          });
        }}
      >
        <select value={sid} onChange={(e) => setSid(e.target.value)} aria-label="Сайт" className="border-2 border-rule-soft bg-bg-deep px-2 text-fg">
          <option value="">сайт…</option>
          {sources.map((s) => (
            <option key={s.id} value={s.id}>
              {s.name}
            </option>
          ))}
        </select>
        <input value={tok} onChange={(e) => setTok(e.target.value)} placeholder="Bearer… / Cookie: …" aria-label="Токен" className="min-w-0 flex-1 border-2 border-rule-soft bg-bg-deep px-2 py-1.5 text-fg" />
        <Button type="submit" size="sm">
          Сохранить
        </Button>
      </form>
    </details>
  );
}

function Download() {
  const s = useSettings().data ?? {};
  const patch = usePatchSettings();
  const root = useOutputRoot();
  const phone = usePhone();
  const free = useQuery({ queryKey: ["disk-free", root], queryFn: () => call("disk_free", { path: root }), enabled: !!root, retry: false });
  const moving = useMove((m) => m.active);
  const progress = useMove((m) => m.progress);
  const target = useMove((m) => m.to);
  const [ask, setAsk] = useState<{ to: string; plan: MovePlan } | null>(null);
  // Новая папка: есть что переносить — спрашиваем; пустая библиотека — просто смена пути.
  const pick = async () => {
    const dir = await call("pick_output_dir");
    if (!dir || dir === root) return;
    try {
      const plan = await call("library_move_plan", { from: root, to: dir });
      if (plan.titles === 0 && plan.files === 0) device.setState({ outputRoot: dir });
      else setAsk({ to: dir, plan });
    } catch (e) {
      toast.error(String(e));
    }
  };
  return (
    <Card title="Скачивание">
      <Row title={phone ? "Память телефона" : "Папка на этом ПК"} hint={`${root}${free.data != null ? ` · свободно ${Math.round(free.data / 1024 ** 3)} ГБ` : ""}`}>
        {!phone && (
          <Button onClick={() => void pick()} disabled={moving}>
            Изменить
          </Button>
        )}
      </Row>
      {moving && (
        <div className="flex flex-col gap-1.5" aria-live="polite">
          <b className="text-[14px]">Переношу библиотеку в {target}</b>
          <MoveBar />
          <span className="num truncate text-[12px] text-dim">
            {moveLabel(progress)}
            {progress?.current ? ` · ${progress.current}` : ""}
          </span>
        </div>
      )}
      <MoveDialog
        ask={ask}
        root={root}
        onClose={() => setAsk(null)}
        onMove={(to) => {
          setAsk(null);
          void moveLibrary(root, to);
        }}
        onSwitch={(to) => {
          setAsk(null);
          device.setState({ outputRoot: to });
          toast("Папка сменена — старые файлы остались на прежнем месте");
        }}
      />
      <Row title="Пропускать скачанное" hint="Сверка по тому и номеру главы, а не по имени папки">
        <Switch checked={s.skipExisting ?? true} onChange={(v) => patch.mutate({ skipExisting: v })} label="Пропускать скачанное" hideLabel />
      </Row>
      <Row title="Собирать CBZ" hint="Архив главы для сторонних читалок">
        <Switch checked={s.makeCbz ?? false} onChange={(v) => patch.mutate({ makeCbz: v })} label="Собирать CBZ" hideLabel />
      </Row>
      <Row title="Проверять новые главы" hint="Как часто клиентский трекер смотрит отслеживаемые тайтлы, часов (1–48)">
        <input
          type="number"
          min={1}
          max={48}
          value={s.trackerHours ?? 6}
          aria-label="Часы между проверками"
          onChange={(e) => patch.mutate({ trackerHours: Math.min(48, Math.max(1, Number(e.target.value) || 6)) })}
          className="num w-20 border-2 border-rule-soft bg-bg-deep px-2 py-1 text-fg mob:min-h-11"
        />
      </Row>
      <AutoRule />
      <TrayAutostart />
    </Card>
  );
}

interface MoveDialogProps {
  ask: { to: string; plan: MovePlan } | null;
  root: string;
  onClose: () => void;
  onMove: (to: string) => void;
  onSwitch: (to: string) => void;
}

/** «Перенести библиотеку (N тайтлов, X ГБ) в …?» — перенести / только сменить папку / отмена. */
function MoveDialog({ ask, root, onClose, onMove, onSwitch }: MoveDialogProps) {
  const p = ask?.plan;
  const short = !!p && p.needs_copy && p.free_bytes != null && p.free_bytes < p.bytes;
  return (
    <Dialog.Root open={!!ask} onOpenChange={(o) => !o && onClose()}>
      <Dialog.Portal>
        <Dialog.Overlay className="fixed inset-0 z-40 bg-black/55" />
        <Dialog.Content className="fixed top-1/3 left-1/2 z-50 flex w-[480px] mob:w-[calc(100%-32px)] -translate-x-1/2 flex-col gap-4 border-2 border-rule bg-panel p-6 shadow-[6px_6px_0_var(--accent)]">
          <Dialog.Title className="font-display m-0 text-[22px] font-normal">Перенести библиотеку?</Dialog.Title>
          <Dialog.Description className="m-0 text-fg-2">
            Перенести библиотеку ({plural(p?.titles ?? 0, ["тайтл", "тайтла", "тайтлов"])}, {size(p?.bytes ?? 0)}) в <b className="break-all">{ask?.to}</b>?
          </Dialog.Description>
          <p className="m-0 text-[13px] text-dim">
            Сейчас: <span className="break-all">{root}</span>. {p?.needs_copy ? "Файлы скопируются со сверкой, старые удалятся после успешной копии." : "Тот же диск — перенос займёт секунды."} Скачка на время переноса встанет на паузу.
          </p>
          {short && p && (
            <p role="alert" className="m-0 text-[13px] text-crit">
              Не хватает места: нужно {size(p.bytes)}, свободно {size(p.free_bytes ?? 0)}. Освободите место или выберите другую папку.
            </p>
          )}
          <div className="flex flex-wrap justify-end gap-2.5">
            <Button variant="ghost" onClick={onClose}>
              Отмена
            </Button>
            <Button onClick={() => ask && onSwitch(ask.to)} sub="старые файлы останутся">
              Только сменить папку
            </Button>
            <Button variant="primary" disabled={short} onClick={() => ask && onMove(ask.to)}>
              Перенести
            </Button>
          </div>
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}

const RULES: [AutoMode, string][] = [
  ["all", "Качать все"],
  ["selected", "Только выбранные"],
  ["notify", "Только уведомлять"],
];

/** Правило устройства для новых глав отслеживаемых (S4 §6, синкается). */
function AutoRule() {
  const rule = useAutoRule();
  const set = async (mode: AutoMode) => {
    queryClient.setQueryData(["s4", "rule"], mode);
    await call("autodl_rule_set", { mode }).catch((e) => toast.error(String(e)));
  };
  return (
    <Row title="Новые главы отслеживаемых" hint={rule.data === "selected" ? "Тайтлы отмечаются на их странице: «Качать новые на этом устройстве»" : "Что делать на этом устройстве, когда трекер нашёл новое"}>
      <div role="radiogroup" aria-label="Новые главы отслеживаемых" className="flex flex-wrap gap-1.5">
        {RULES.map(([id, label]) => (
          <button
            key={id}
            type="button"
            role="radio"
            aria-checked={rule.data === id}
            onClick={() => void set(id)}
            className={clsx("cursor-pointer border-2 px-3 py-1.5 text-[13px] font-semibold mob:min-h-11", rule.data === id ? "border-rule bg-fg text-bg" : "border-rule-soft text-fg-2")}
          >
            {label}
          </button>
        ))}
      </div>
    </Row>
  );
}

/** Управление читалкой на ПК — клавиши и мышь (Reader.tsx: onKey, onWheel, лупа). */
const READER_KEYS: [string, string][] = [
  ["← →, Пробел", "страницы"],
  ["[ ]", "главы"],
  ["F", "полный экран"],
  ["Shift", "лупа ×2.5"],
  ["Ctrl + колесо", "масштаб"],
  ["?", "все клавиши"],
];

/** На телефоне — только то, что читалка умеет пальцем (Reader.tsx: PageView
 * — три зоны тапа и свайп ≥ 50 px, ScrollView — тап, панели Top/Bottom). */
const READER_TOUCH: [string, string][] = [
  ["Тап по краю", "страница назад / вперёд (в RTL — наоборот)"],
  ["Тап по центру", "показать или скрыть панели"],
  ["Свайп", "влево — вперёд, вправо — назад"],
  ["Лента", "листай вверх-вниз, тап — панели"],
  ["Панель сверху", "масштаб, RTL, лента, закладка, список глав"],
  ["Панель снизу", "миниатюры страниц и соседние главы"],
];

function ReaderPrefs() {
  const phone = usePhone();
  return (
    <Card title="Читалка">
      <p className="m-0 text-[14px] text-fg-2">Масштаб, направление (RTL) и режим (страницы или лента) запоминаются для каждого тайтла и синхронизируются между устройствами.</p>
      <dl
        aria-label={phone ? "Управление касаниями" : "Клавиши"}
        className="m-0 grid grid-cols-[140px_1fr] gap-x-6 gap-y-1.5 text-[13px] mob:grid-cols-[112px_minmax(0,1fr)] mob:gap-x-3 mob:gap-y-2"
      >
        {(phone ? READER_TOUCH : READER_KEYS).map(([k, v]) => (
          <div key={k} className="contents">
            <dt className={phone ? "font-semibold" : "num"}>{k}</dt>
            <dd className="m-0 text-fg-2">{v}</dd>
          </div>
        ))}
      </dl>
    </Card>
  );
}

function Privacy() {
  const s = useSettings().data ?? {};
  const patch = usePatchSettings();
  return (
    <Card title="Приватность">
      <Row title="Отправлять отчёты о сбоях" hint="Какой сайт и на каком шаге упал, версия приложения. Без токенов и содержимого страниц">
        <Switch checked={s.reports ?? true} onChange={(v) => patch.mutate({ reports: v })} label="Отправлять отчёты о сбоях" hideLabel />
      </Row>
      <details className="text-[13px]">
        <summary className="cursor-pointer text-link">Что мы храним</summary>
        <ul className="m-0 mt-2 flex flex-col gap-1 pl-5 text-fg-2">
          <li>Ник и email Google (email виден только администратору).</li>
          <li>Прогресс, прочитанные главы, закладки, отслеживаемые тайтлы, настройки читалки.</li>
          <li>Историю поиска и «недавно смотрел» — последние 50 записей.</li>
          <li>Входы на сайты — зашифрованными (AES-GCM).</li>
          <li>Отчёты о сбоях — 30 дней. Ночной бэкап базы — 14 дней.</li>
          <li>Скачанная манга на сервер не попадает: она только на твоих устройствах.</li>
        </ul>
      </details>
    </Card>
  );
}

function About() {
  const auth = useAuth();
  const version = useQuery({
    queryKey: ["app-version"],
    queryFn: () => (import.meta.env.VITE_IPC === "fake" ? Promise.resolve("3.0.0") : getVersion()),
    staleTime: Infinity,
  });
  const upd = useQuery({ queryKey: ["update"], queryFn: () => call("update_status"), enabled: has("update_status") });
  const [busy, setBusy] = useState(false);
  const [progress, setProgress] = useState<number | null>(null);
  useEffect(() => on("update://progress", (p) => setProgress(p.total ? Math.round((p.downloaded / p.total) * 100) : null)), []);
  const check = async () => {
    setBusy(true);
    try {
      queryClient.setQueryData(["update"], await call("update_check"));
    } catch (e) {
      toast.error(String(e));
    } finally {
      setBusy(false);
    }
  };
  const u = upd.data;
  const state = !u ? "" : u.error ? u.error : u.available ? `доступна ${u.available}` : "последняя";
  return (
    <Card title="О программе">
      <Row
        title={`MangaDL ${u?.current ?? version.data ?? ""}`}
        hint={[state, u?.checked_at ? `проверено ${ago(u.checked_at * 1000)}` : "", `сервер: ${auth.data?.server ?? "—"}`].filter(Boolean).join(" · ")}
      >
        {u?.configured && (
          <span className="flex flex-wrap gap-2">
            <Button className={TAP} disabled={busy} onClick={() => void check()}>
              {busy ? "Проверяю…" : "Проверить обновления"}
            </Button>
            {u.available && (
              <Button variant="primary" className={TAP} disabled={progress != null} onClick={() => void call("update_install").catch((e) => toast.error(String(e)))}>
                {progress != null ? `Скачиваю ${progress}%` : `Обновить до ${u.available}`}
              </Button>
            )}
          </span>
        )}
      </Row>
      {u?.notes && <p className="m-0 text-[13px] text-fg-2">{u.notes}</p>}
    </Card>
  );
}
