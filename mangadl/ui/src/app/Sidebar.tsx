// Сайдбар (D30, UI-SPEC § 3): бренд → «Найти… Ctrl K» → 4 раздела → мини-панель
// загрузок и аватар. Окно < 1024 px — рейка иконок 64 px (спека § 7.3), только CSS.
import clsx from "clsx";
import { Bookmark, Home, Search, Trophy, type LucideIcon } from "lucide-react";
import { Tooltip } from "radix-ui";
import { Link, useLocation } from "wouter";
import { Avatar } from "../components/Avatar";
import { Bar } from "../components/Bar";
import { useAuth, useAutoOutcomes } from "../ipc/queries";
import { useDownloadsState } from "../state/downloads";
import { useUi } from "../state/ui";
import { downloads } from "./runtime";

const SECTIONS: { to: string; label: string; icon: LucideIcon; match: (p: string) => boolean }[] = [
  { to: "/", label: "Главная", icon: Home, match: (p) => p === "/" },
  { to: "/search", label: "Поиск", icon: Search, match: (p) => p.startsWith("/search") || p.startsWith("/title") },
  { to: "/mine", label: "Моё", icon: Bookmark, match: (p) => p.startsWith("/mine") },
  { to: "/top", label: "Топ-100", icon: Trophy, match: (p) => p.startsWith("/top") },
];

/** Подпись в рейке: в широком окне её нет, в узком — подсказка при наведении. */
function RailTip({ label, children }: { label: string; children: React.ReactNode }) {
  return (
    <Tooltip.Root>
      <Tooltip.Trigger asChild>{children}</Tooltip.Trigger>
      <Tooltip.Portal>
        <Tooltip.Content
          side="right"
          sideOffset={8}
          className="z-50 hidden border-2 border-rule bg-panel px-2 py-1 text-[13px] shadow-[3px_3px_0_var(--accent)] max-lg:block"
        >
          {label}
        </Tooltip.Content>
      </Tooltip.Portal>
    </Tooltip.Root>
  );
}

export function Sidebar() {
  const [path] = useLocation();
  const auto = useAutoOutcomes();
  const setUi = useUi((s) => s.set);
  const fresh = (auto.data ?? []).filter((o) => o.count > 0).length;

  return (
    <aside className="sticky top-0 flex h-screen w-[232px] shrink-0 flex-col gap-7 border-r-2 border-rule bg-bg-deep px-4 py-[22px] max-lg:w-16 max-lg:items-center max-lg:px-2 mob:fixed mob:inset-x-0 mob:top-auto mob:bottom-0 mob:z-40 mob:h-auto mob:w-full mob:flex-row mob:gap-0 mob:border-t-2 mob:border-r-0 mob:px-1 mob:pt-1 mob:pb-[calc(4px+var(--safe-b))]">
      <div className="flex items-center gap-2.5 mob:hidden">
        <span className="font-display text-[26px] leading-none text-accent-2" aria-hidden="true">
          漫
        </span>
        <span className="font-display text-[19px] tracking-[.02em] max-lg:sr-only">MangaDL</span>
      </div>

      <RailTip label="Найти… Ctrl K">
        <button
          type="button"
          onClick={() => setUi({ palette: true })}
          className="flex w-full cursor-pointer items-center justify-between border-2 border-rule-soft px-3 py-[9px] text-[14px] font-medium text-dim [@media(hover:hover)]:hover:border-fg max-lg:w-11 max-lg:justify-center max-lg:px-0 mob:hidden"
        >
          <span className="flex items-center gap-2">
            <Search size={16} aria-hidden="true" />
            <span className="max-lg:sr-only">Найти…</span>
          </span>
          <kbd className="num border-[1.5px] border-rule-soft px-1.5 text-[11px] max-lg:sr-only">Ctrl K</kbd>
        </button>
      </RailTip>

      <nav aria-label="Разделы" className="flex w-full flex-col gap-1.5 mob:w-auto mob:flex-1 mob:flex-row mob:gap-0">
        {SECTIONS.map(({ to, label, icon: Icon, match }) => {
          const on = match(path);
          return (
            <RailTip key={to} label={label}>
              <Link
                href={to}
                aria-current={on ? "page" : undefined}
                className={clsx(
                  "relative flex w-full items-center gap-3 border-2 px-3 py-2.5 text-[15px] font-medium no-underline max-lg:justify-center max-lg:px-0 mob:min-h-11 mob:flex-1",
                  on
                    ? "-translate-x-0.5 -translate-y-0.5 border-rule bg-accent text-accent-fg shadow-[3px_3px_0_var(--rule)]"
                    : "border-transparent text-fg-2 [@media(hover:hover)]:hover:border-rule-soft [@media(hover:hover)]:hover:text-fg",
                )}
              >
                <Icon size={18} aria-hidden="true" />
                <span className="max-lg:sr-only">{label}</span>
                {to === "/mine" && fresh > 0 && (
                  <span
                    className={clsx(
                      "num ml-auto text-[11px] max-lg:absolute max-lg:top-0.5 max-lg:right-1",
                      on ? "text-accent-fg" : "text-accent-2-fg",
                    )}
                  >
                    +{fresh}
                    <span className="sr-only"> новых</span>
                  </span>
                )}
              </Link>
            </RailTip>
          );
        })}
      </nav>

      <div className="mt-auto flex w-full flex-col gap-3.5 mob:mt-0 mob:w-auto mob:flex-row mob:items-center mob:gap-1">
        <MiniDownloads onOpen={() => setUi({ downloads: true })} />
        <Account />
      </div>
    </aside>
  );
}

function MiniDownloads({ onOpen }: { onOpen: () => void }) {
  const { job, queue, history } = useDownloadsState(downloads, (s) => s);
  const p = job?.progress;
  const chapter = job && p ? job.chapters[Math.min(p.chapters_done, job.chapters.length - 1)]?.number : undefined;
  const status = job ? `идёт${queue.length ? ` · +${queue.length}` : ""}` : history.length ? `готово · ${history.length}` : "пусто";
  const pages = p && p.pages_total ? p.pages_done / p.pages_total : 0;

  return (
    <RailTip label={job ? `Загрузки: ${job.title}` : "Загрузки"}>
      <button
        type="button"
        onClick={onOpen}
        className="flex w-full cursor-pointer flex-col gap-2 border-2 border-rule-soft p-3 text-left [@media(hover:hover)]:hover:border-fg max-lg:w-11 max-lg:items-center max-lg:p-2"
      >
        <span className="flex w-full justify-between max-lg:sr-only">
          <span className="eyebrow !text-fg">Загрузки</span>
          <span className={clsx("num text-[11px]", job ? "text-accent-2-fg" : "text-dim")}>{status}</span>
        </span>
        {job && (
          <>
            <span className="truncate text-[13px] font-medium max-lg:hidden">
              {job.title}
              {chapter && ` · гл. ${chapter}`}
            </span>
            <Bar value={pages} label="Страницы текущей главы" className="w-full" />
            {p && (
              <span className="num text-[11px] text-dim max-lg:hidden">
                стр. {p.pages_done} / {p.pages_total}
              </span>
            )}
          </>
        )}
        {!job && (
          <span className="hidden max-lg:block" aria-hidden="true">
            ↓
          </span>
        )}
      </button>
    </RailTip>
  );
}

function Account() {
  const auth = useAuth();
  const a = auth.data;
  const nick = a?.nick ?? "…";
  const sync = !a ? "" : a.pending > 0 ? `ждут отправки: ${a.pending}` : a.last_sync ? "синхронизировано" : "ещё не синхронизировано";
  return (
    <RailTip label={`${nick} · ${sync}`}>
      <Link
        href="/settings/account"
        className="flex w-full items-center gap-2.5 border-2 border-transparent p-2 text-fg no-underline [@media(hover:hover)]:hover:border-rule-soft max-lg:justify-center max-lg:p-1"
      >
        <Avatar nick={nick} />
        <span className="flex min-w-0 flex-col max-lg:sr-only">
          <span className="truncate text-[14px] font-semibold">{nick}</span>
          <span className="truncate text-[11px] text-dim">ПК · {sync}</span>
        </span>
      </Link>
    </RailTip>
  );
}
