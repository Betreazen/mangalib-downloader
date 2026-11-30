// Онбординг (D13, UI-SPEC § 5; макеты OnbLogin/OnbNick/OnbImport/OnbSetup):
// вход → ник и 18+ → прошлая версия (только если нашлась) → папка и тема.
import { useQuery } from "@tanstack/react-query";
import clsx from "clsx";
import { useEffect, useState, type ReactNode } from "react";
import { toast } from "sonner";
import { useLocation, useRoute } from "wouter";
import { queryClient } from "../../app/runtime";
import { Avatar } from "../../components/Avatar";
import { Button } from "../../components/Button";
import { TrayAutostart } from "../../components/TrayAutostart";
import { call, on } from "../../ipc/api";
import { useAuth, useBootstrap, useOutputRoot, usePatchSettings, usePhone, useSettings } from "../../ipc/queries";
import { loginError } from "../../lib/loginError";
import { device } from "../../state/device";

export const NICK_RE = /^[A-Za-zА-Яа-яЁё0-9_]{3,24}$/;
const V2_SETTINGS = "mangadl.settings.v2";

/** Настройки v2 из localStorage — импорт переносит их в аккаунт (S1 § 9). */
function v2Settings(): { outputRoot?: string } | null {
  try {
    return JSON.parse(localStorage.getItem(V2_SETTINGS) ?? "null");
  } catch {
    return null;
  }
}

/** Сводка прошлой версии: шаг импорта показывается, только если она не пуста. */
export function useV2Scan() {
  const root = useOutputRoot();
  const v2 = v2Settings();
  const outputRoot = v2?.outputRoot || root;
  return useQuery({
    queryKey: ["import-v2", outputRoot],
    queryFn: async () => ({ outputRoot, ...(await call("import_v2_scan", { outputRoot, settings: v2 })) }),
    enabled: !!outputRoot,
    staleTime: Infinity,
  });
}

const found = (s?: { titles: number; read: number; bookmarks: number; logins: number }) =>
  !!s && s.titles + s.read + s.bookmarks + s.logins > 0;

export function Onboarding() {
  const [, params] = useRoute("/welcome/:step");
  const step = params?.step ?? "login";
  if (step === "login") return <Login />;
  return (
    <div className="mx-auto flex min-h-full max-w-[760px] flex-col gap-8 px-8 py-10 mob:gap-6 mob:px-4 mob:pt-5 mob:pb-[calc(var(--safe-b)+20px)]">
      <Steps step={step} />
      {step === "nick" && <Nick />}
      {step === "import" && <Import />}
      {step === "setup" && <Setup />}
    </div>
  );
}

function Steps({ step }: { step: string }) {
  const scan = useV2Scan();
  const list = [["nick", "Ник и 18+"], ...(found(scan.data) ? [["import", "Прошлая версия"]] : []), ["setup", "Папка и тема"]];
  const cur = list.findIndex(([id]) => id === step);
  return (
    <ol className="m-0 flex list-none gap-3 p-0 mob:gap-2" aria-label="Шаги">
      {list.map(([id, label], i) => (
        <li
          key={id}
          aria-current={i === cur ? "step" : undefined}
          className={clsx(
            "flex min-w-0 flex-1 items-center gap-2 border-2 px-3 py-2.5 text-[13px] mob:gap-1.5 mob:px-2 mob:py-2 mob:text-[12px] mob:leading-tight",
            i === cur ? "border-rule bg-accent font-semibold text-accent-fg" : i < cur ? "border-ok text-ok" : "border-rule-soft text-dim",
          )}
        >
          <span className="num">{i + 1}</span> {label}
        </li>
      ))}
    </ol>
  );
}

function Login() {
  const [, navigate] = useLocation();
  const auth = useAuth();
  const [state, setState] = useState<"idle" | "wait" | "denied">("idle");
  const [error, setError] = useState("");

  useEffect(
    () =>
      on("auth://done", async (d) => {
        if (d.ok) {
          await queryClient.invalidateQueries({ queryKey: ["auth"] });
          navigate(d.needs_nick ? "/welcome/nick" : "/");
        } else {
          setState(d.error === "вход отменён" ? "idle" : "denied");
          setError(d.error ?? "");
        }
      }),
    [navigate],
  );
  // Вошёл, но без ника (перезапуск посреди онбординга) — сразу к нику.
  useEffect(() => {
    if (auth.data?.signed_in) navigate(auth.data.nick ? "/" : "/welcome/nick");
  }, [auth.data, navigate]);

  const login = () => {
    setState("wait");
    call("auth_login").catch((e) => {
      setState("denied");
      setError(String(e));
    });
  };

  // Телефон (mob:): одна колонка — сверху компактная плашка (полоса + текст +
  // узкая полоса сбоку), ниже вход; кнопка и ошибка — на первом экране 360×780.
  return (
    <div className="flex min-h-full mob:flex-col">
      <section
        className="relative grid min-w-0 flex-[1_1_560px] grid-cols-6 grid-rows-6 gap-3 border-r-2 border-rule p-10 mob:flex-none mob:grid-cols-[minmax(0,1fr)_20px] mob:grid-rows-[10px_auto] mob:gap-2 mob:border-r-0 mob:border-b-2 mob:p-4"
        aria-hidden="true"
      >
        <div className="halftone col-[1/5] row-[1/3] border-2 border-rule bg-accent mob:col-[1/3] mob:row-[1/2]" />
        <div className="col-[5/7] row-[1/4] border-2 border-rule bg-bg-deep [background-image:radial-gradient(rgba(233,234,240,.22)_1.2px,transparent_1.5px)] [background-size:7px_7px] mob:hidden" />
        <div className="col-[1/5] row-[3/6] flex flex-col justify-end gap-4 border-2 border-rule bg-bg-deep p-7 mob:col-[1/2] mob:row-[2/3] mob:gap-2 mob:p-4">
          <span className="font-display text-[44px] leading-none text-accent-2 mob:text-[26px]">漫</span>
          <p className="font-display m-0 text-[46px] leading-[1.02] text-balance mob:text-[24px] mob:leading-[1.1]">Манга с 13 сайтов в одном месте</p>
          <p className="m-0 max-w-[40ch] text-[16px] text-fg-2 mob:text-[13px] mob:leading-snug">
            Ищет сразу везде, качает оттуда, где глав больше всего. Прогресс и закладки сами переезжают между твоими устройствами.
          </p>
        </div>
        <div className="halftone col-[5/7] row-[4/7] border-2 border-rule bg-accent-2 mob:col-[2/3] mob:row-[2/3]" />
        <div className="col-[1/5] row-[6/7] border-2 border-rule bg-bg-deep [background-image:radial-gradient(rgba(233,234,240,.22)_1.2px,transparent_1.5px)] [background-size:7px_7px] mob:hidden" />
      </section>
      <section className="flex min-w-0 flex-[0_1_460px] flex-col justify-center gap-5 px-12 py-16 mob:flex-auto mob:justify-start mob:gap-4 mob:px-4 mob:pt-5 mob:pb-[calc(var(--safe-b)+20px)]">
        <span className="eyebrow">MangaDL · вход</span>
        <h1 className="font-display m-0 text-[30px] font-normal mob:text-[24px]">Войди, чтобы начать</h1>
        {state === "wait" ? (
          <div role="status" className="flex items-center justify-between gap-3 border-2 border-rule-soft p-4">
            <span>Ждём ответа из браузера…</span>
            <Button size="sm" onClick={() => void call("auth_cancel")}>
              Отмена
            </Button>
          </div>
        ) : (
          // Кнопка Google — светлая плашка с синей тенью (макет OnbLogin), не основная синяя.
          <Button onClick={login} className="w-full !border-rule bg-[#f7f8f5] py-3.5 !text-[#0f1016] shadow-[4px_4px_0_var(--accent)]">
            <span aria-hidden="true" className="inline-flex h-[22px] w-[22px] items-center justify-center bg-[#4285f4] font-sans text-[16px] font-bold text-white">
              G
            </span>
            Войти через Google
          </Button>
        )}
        {state === "denied" && (
          <p role="alert" className="m-0 border-2 border-crit p-3 text-[14px] text-crit">
            {loginError(error)}
          </p>
        )}
        <p className="m-0 text-[13px] leading-relaxed text-dim mob:text-[14px] mob:leading-normal">
          Откроется браузер. После входа вернись сюда — окно продолжит само. Доступ по приглашению: email должен быть в списке у администратора.
        </p>
      </section>
    </div>
  );
}

function Card({ on, title, children, onClick, swatch }: { on: boolean; title: string; children: ReactNode; onClick: () => void; swatch?: [string, string, string] }) {
  return (
    <button
      type="button"
      role="radio"
      aria-checked={on}
      onClick={onClick}
      className={clsx("flex flex-1 cursor-pointer flex-col gap-1.5 border-2 p-4 text-left", on ? "border-rule bg-panel shadow-[4px_4px_0_var(--accent-2)]" : "border-rule-soft")}
    >
      {swatch && (
        <span aria-hidden="true" className="mb-2 grid grid-cols-[1fr_2fr_1fr] gap-1.5 border-2 border-rule p-1.5" style={{ background: swatch[1] }}>
          {swatch.map((c, i) => (
            <i key={i} className="h-12 border-2 border-[#0f1016]/30" style={{ background: c }} />
          ))}
        </span>
      )}
      <b className="text-[15px]">{title}</b>
      <span className="text-[13px] text-fg-2">{children}</span>
    </button>
  );
}

function Nav({ back, next, nextLabel = "Дальше", busy, extra, left }: { back?: () => void; next: () => void; nextLabel?: string; busy?: boolean; extra?: ReactNode; left?: ReactNode }) {
  return (
    // Телефон: столбик на всю ширину, основная кнопка сверху (под большой палец).
    <div className="mt-auto flex items-center justify-between gap-3 pt-4 mob:flex-col-reverse mob:items-stretch">
      {left ?? (back ? <Button onClick={back}>Назад</Button> : <span className="mob:hidden" />)}
      <span className="flex gap-2.5 mob:flex-col-reverse">
        {extra}
        <Button variant="primary" onClick={next} disabled={busy}>
          {nextLabel}
        </Button>
      </span>
    </div>
  );
}

function Nick() {
  const [, navigate] = useLocation();
  const auth = useAuth();
  const scan = useV2Scan();
  const patch = usePatchSettings();
  const adult = useSettings().data?.adult ?? false;
  const [nick, setNick] = useState(auth.data?.nick ?? "");
  const [err, setErr] = useState("");
  const [busy, setBusy] = useState(false);
  const ok = NICK_RE.test(nick);
  // Занятость — на лету (nick_check S1), с паузой 300 мс после ввода.
  const [free, setFree] = useState<{ nick: string; available: boolean; error: string | null } | null>(null);
  useEffect(() => {
    if (!ok) return;
    const t = setTimeout(() => {
      void call("nick_check", { nick })
        .then((r) => setFree({ nick, ...r }))
        .catch(() => {});
    }, 300);
    return () => clearTimeout(t);
  }, [nick, ok]);
  const check = free?.nick === nick ? free : null;

  const next = async () => {
    if (!ok) return setErr("3–24 символа: буквы, цифры и _");
    setBusy(true);
    try {
      await call("set_nick", { nick });
      await queryClient.invalidateQueries({ queryKey: ["auth"] });
      navigate(found(scan.data) ? "/welcome/import" : "/welcome/setup");
    } catch (e) {
      setErr(String(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <>
      <section className="flex flex-col gap-4">
        <h1 className="font-display m-0 text-[30px] font-normal mob:text-[24px]">Как тебя подписывать?</h1>
        <div className="flex items-center gap-4 mob:gap-3">
          <Avatar nick={nick || "?"} size={76} />
          <label className="flex min-w-0 flex-1 flex-col gap-1.5">
            <span className="eyebrow">Ник</span>
            <input
              value={nick}
              autoFocus
              onChange={(e) => {
                setNick(e.target.value);
                setErr("");
              }}
              aria-invalid={!!err}
              aria-describedby="nick-hint"
              className="min-w-0 border-2 border-rule bg-bg-deep px-3 py-2.5 text-[18px] text-fg"
            />
          </label>
        </div>
        {/* Свободен ли ник, знает только сервер: проверка при «Дальше» (set_nick). */}
        <span id="nick-hint" aria-live="polite" className={clsx("text-[13px]", err || (check && !check.available) ? "text-crit" : ok ? "text-ok" : "text-dim")}>
          {err || (check ? (check.available ? "свободен" : (check.error ?? "занят")) : ok ? "подходит" : "3–24 символа: буквы, цифры и _")} · сменить можно в настройках
        </span>
      </section>
      <section className="flex flex-col gap-3" aria-labelledby="adult-h">
        <h2 id="adult-h" className="font-display m-0 text-[20px] font-normal">
          Взрослый контент
        </h2>
        <div role="radiogroup" aria-labelledby="adult-h" className="flex gap-3 mob:flex-col">
          <Card on={!adult} title="Скрывать 18+" onClick={() => patch.mutate({ adult: false })}>
            HentaiLib и YaoiLib не ищутся. Тайтлы с меткой 18+ не видны в поиске, топе, «Моём» и истории.
          </Card>
          <Card on={adult} title="Показывать 18+" onClick={() => patch.mutate({ adult: true })}>
            Всё ищется и показывается. Тайтлы с меткой отмечены значком 18+.
          </Card>
        </div>
        <p className="m-0 text-[12px] text-dim">Скачанные файлы никогда не удаляются. Метку отдают не все сайты, поэтому фильтр может пропустить отдельные тайтлы.</p>
      </section>
      <Nav
        next={() => void next()}
        busy={busy}
        left={
          <Button
            onClick={async () => {
              await call("auth_logout", { force: false }).catch(() => {});
              await queryClient.invalidateQueries({ queryKey: ["auth"] });
              navigate("/welcome/login");
            }}
          >
            Выйти
          </Button>
        }
      />
    </>
  );
}

function Import() {
  const [, navigate] = useLocation();
  const scan = useV2Scan();
  const boot = useBootstrap();
  const siteName = (id: string) => boot.data?.sources.find((x) => x.id === id)?.name ?? id;
  const [busy, setBusy] = useState(false);
  const s = scan.data;
  if (!s) return <p className="text-dim">Смотрю прошлую версию…</p>;

  const apply = async () => {
    setBusy(true);
    try {
      const r = await call("import_v2_apply", { outputRoot: s.outputRoot, settings: v2Settings() });
      toast(`Перенесено: ${r.titles} тайтлов, ${r.read} глав, ${r.bookmarks} закладок`);
      await queryClient.invalidateQueries();
      navigate("/welcome/setup");
    } catch (e) {
      toast.error(String(e));
    } finally {
      setBusy(false);
    }
  };

  const stats: [number, string][] = [
    [s.titles, "тайтлов"],
    [s.read, "прочитано глав"],
    [s.bookmarks, "закладок"],
    [s.logins, "входов на сайты"],
  ];
  return (
    <>
      <section className="flex flex-col gap-2">
        <h1 className="font-display m-0 text-[30px] font-normal mob:text-[24px]">Нашли библиотеку прошлой версии</h1>
        <span className="num text-[13px] break-all text-dim">
          {s.path || s.outputRoot}
          {s.last_used_ms != null && ` · последний запуск v2: ${new Date(s.last_used_ms).toLocaleDateString("ru-RU", { day: "numeric", month: "long" })}`}
        </span>
      </section>
      <div className="grid grid-cols-4 border-2 border-rule shadow-[6px_6px_0_var(--accent-2)] mob:grid-cols-2">
        {stats.map(([n, l]) => (
          <div
            key={l}
            className="flex min-w-0 flex-col gap-1 border-r-2 border-rule-soft p-4 last:border-r-0 mob:p-3 mob:nth-[2n]:border-r-0 mob:nth-[-n+2]:border-b-2"
          >
            <b className="font-display text-[32px] leading-none font-normal mob:text-[26px]">{n.toLocaleString("ru-RU")}</b>
            <span className="eyebrow">{l}</span>
          </div>
        ))}
      </div>
      <section className="flex flex-col gap-2 text-[14px]" aria-label="Что перенесётся">
        <span className="eyebrow">Что перенесётся в аккаунт</span>
        <span>✓ Где остановился в каждом тайтле, прочитанные главы, закладки с заметками</span>
        <span>✓ Отслеживаемые тайтлы{s.tracked ? ` (${s.tracked})` : ""} и настройки читалки</span>
        {s.logins > 0 && <span>✓ Входы на {s.sites.length ? s.sites.map(siteName).join(", ") : `сайты (${s.logins})`}</span>}
        <span className="text-dim">— Скачанные главы остаются на месте, копировать ничего не нужно. Файлы прошлой версии не удаляются.</span>
      </section>
      <Nav
        back={() => navigate("/welcome/nick")}
        next={() => void apply()}
        nextLabel="Перенести в аккаунт"
        busy={busy}
        extra={<Button onClick={() => navigate("/welcome/setup")}>Не сейчас</Button>}
      />
      <p className="m-0 text-[12px] text-dim">«Не сейчас» — перенести можно позже: Настройки → Импорт из v2</p>
    </>
  );
}

function Setup() {
  const [, navigate] = useLocation();
  const scan = useV2Scan();
  const root = useOutputRoot();
  const theme = useSettings().data?.theme ?? "dark";
  const patch = usePatchSettings();
  const phone = usePhone();
  const free = useQuery({ queryKey: ["disk-free", root], queryFn: () => call("disk_free", { path: root }), enabled: !!root, retry: false });

  const pick = async () => {
    const dir = await call("pick_output_dir");
    if (dir) device.setState({ outputRoot: dir });
  };
  const done = () => {
    device.setState({ tour: 0 });
    navigate("/");
  };

  return (
    <>
      <h1 className="font-display m-0 text-[30px] font-normal mob:text-[24px]">Последние штрихи</h1>
      {/* Телефон: папку не выбрать (нет пути ФС за SAF) — только где лежит и сколько места. */}
      <section className="flex flex-col gap-2">
        <span className="eyebrow">{phone ? "Где хранится манга на этом телефоне" : "Куда качать мангу на этом ПК"}</span>
        {phone ? (
          <span className="num text-[13px] [overflow-wrap:anywhere] text-fg-2">{root}</span>
        ) : (
          <div className="flex gap-2.5">
            <input
              value={root}
              onChange={(e) => device.setState({ outputRoot: e.target.value })}
              aria-label="Папка для манги"
              className="num min-w-0 flex-1 border-2 border-rule-soft bg-bg-deep px-3 py-2.5 text-[14px] text-fg"
            />
            <Button onClick={() => void pick()}>Выбрать…</Button>
          </div>
        )}
        <span className="text-[12px] text-dim">
          {free.data != null && `Свободно ${Math.round(free.data / 1024 ** 3)} ГБ · `}
          {found(scan.data) ? "найдена библиотека v2 · " : ""}
          {phone ? "в памяти приложения" : "папка своя у каждого устройства"}
        </span>
      </section>
      <section className="flex flex-col gap-2" aria-labelledby="theme-h">
        <span id="theme-h" className="eyebrow">
          Тема
        </span>
        <div role="radiogroup" aria-labelledby="theme-h" className="flex gap-3 mob:flex-col">
          <Card on={theme === "dark"} title="Тушь" swatch={["#6d85ff", "#0f1016", "#ff5c9e"]} onClick={() => patch.mutate({ theme: "dark" })}>
            тёмная, по умолчанию
          </Card>
          <Card on={theme === "light"} title="Бумага" swatch={["#2b4bff", "#eceee9", "#f5307f"]} onClick={() => patch.mutate({ theme: "light" })}>
            светлая
          </Card>
        </div>
      </section>
      <TrayAutostart compact />
      <Nav back={() => navigate(found(scan.data) ? "/welcome/import" : "/welcome/nick")} next={done} nextLabel="Готово" />
    </>
  );
}
