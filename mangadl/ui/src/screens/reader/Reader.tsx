// Читалка (UI-SPEC § 5, D27; макеты Reader/ReaderClean). Всегда тёмная.
import clsx from "clsx";
import { ArrowLeft, Bookmark, List, Maximize, Search, X } from "lucide-react";
import { useEffect, useEffectEvent, useRef, useState, type MouseEvent, type PointerEvent } from "react";
import { toast } from "sonner";
import { useLocation, useSearch } from "wouter";
import { usePhone } from "../../ipc/queries";
import { byVolume, chapterName } from "../../lib/chapters";
import { useReader, type ReaderModel, type Zoom } from "./useReader";

const HIDE_MS = 2000;
const NEXT_MS = 3000;
const SWIPE_PX = 50;
const LOUPE = 2.5;

export function Reader() {
  const params = new URLSearchParams(useSearch());
  const dir = params.get("dir") ?? "";
  const r = useReader(dir, params.get("ch"), Number(params.get("p")) || 0);
  const [, navigate] = useLocation();
  const close = () => navigate(`/title?dir=${encodeURIComponent(dir)}`);
  const chrome = useChrome();
  // Карточка «Конец главы»: для какой главы открыта и на какой странице.
  // Видна, только пока это та же глава и страница не ушла назад, — любая
  // смена главы (кнопка, `]`, список) и листание/скролл назад её закрывают.
  const [end, setEnd] = useState<{ dir: string; page: number } | null>(null);
  // Глава, где карточку закрыли Esc: второй раз для неё не показываем.
  const stayed = useRef<string | null>(null);
  const dirKey = r.chapter?.dir ?? "";
  const showEnd = !!end && end.dir === dirKey && r.page >= end.page;
  const openEnd = () => {
    if (stayed.current !== dirKey) setEnd({ dir: dirKey, page: r.page });
  };
  const stay = () => {
    stayed.current = dirKey;
    setEnd(null);
  };
  const [help, setHelp] = useState(false);
  // Телефон (mob:): список глав — по кнопке «Главы», поверх страницы; на ПК он всегда сбоку.
  const [list, setList] = useState(false);
  const phone = usePhone();
  const [scale, setScale] = useState(1);
  const zoom: Zoom = r.prefs.zoom ?? "height";
  const rtl = r.prefs.rtl;

  useWebtoonToast(r);

  // Пока страницы главы не загрузились, листать нельзя: иначе пустая глава
  // «кончается» сразу (next) или уводит в предыдущую (prev).
  const next = () => {
    if (!r.list.length) return;
    if (r.page < r.list.length - 1) return r.setPage(r.page + 1);
    r.markRead();
    // После Esc «вперёд» на последней странице сразу ведёт в следующую главу.
    if (stayed.current === dirKey) r.goChapter(r.idx + 1);
    else openEnd();
  };
  const prev = () => {
    if (!r.list.length) return;
    if (r.page > 0) return r.setPage(r.page - 1);
    r.goChapter(r.idx - 1, true);
  };
  const toNext = () => {
    setEnd(null);
    if (!r.goChapter(r.idx + 1)) close();
  };

  // Клавиши (не анимируются, D28). Esc: отмена автоперехода → справка → выход.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.target instanceof HTMLInputElement) return;
      const fwd = rtl ? "ArrowLeft" : "ArrowRight";
      const back = rtl ? "ArrowRight" : "ArrowLeft";
      if (e.key === "Escape") {
        if (showEnd) stay();
        else if (help) setHelp(false);
        else if (!document.fullscreenElement) close();
      } else if (!r.scroll && (e.key === fwd || e.key === " ")) {
        e.preventDefault();
        next();
      } else if (!r.scroll && e.key === back) prev();
      else if (e.key === "]") r.goChapter(r.idx + 1);
      else if (e.key === "[") r.goChapter(r.idx - 1);
      else if (e.code === "KeyF") void (document.fullscreenElement ? document.exitFullscreen() : document.documentElement.requestFullscreen());
      else if (e.key === "?") setHelp((v) => !v);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  });

  // Карточку скрыла смена главы или листание назад — забываем её, чтобы при
  // возврате в ту главу она не всплыла снова.
  useEffect(() => {
    if (end && !showEnd) setEnd(null);
  }, [end, showEnd]);

  // Автопереход к следующей главе через 3 с (Esc — остаться). Таймер зависит
  // только от видимости карточки: раньше эффект без зависимостей перезапускал
  // его на каждом рендере (синк, мышь, скрытие панелей), и 3 с не истекали.
  const autoNext = useEffectEvent(() => toNext());
  const hasNext = !!r.chapters[r.idx + 1];
  useEffect(() => {
    if (!showEnd || !hasNext) return;
    const t = setTimeout(autoNext, NEXT_MS);
    return () => clearTimeout(t);
  }, [showEnd, hasNext]);

  // Ctrl + колесо — масштаб.
  const onWheel = (e: React.WheelEvent) => {
    if (!e.ctrlKey) return;
    setScale((s) => Math.min(4, Math.max(0.5, +(s * (e.deltaY < 0 ? 1.1 : 1 / 1.1)).toFixed(2))));
  };

  if (r.detail.isError) return <Fail text={String(r.detail.error)} onClose={close} />;

  return (
    <div className="dark-reader fixed inset-0 flex flex-col bg-bg-reader text-[#e9eaf0] mob:pt-[var(--safe-t)]" onMouseMove={chrome.onMove} onWheel={onWheel}>
      <div className="h-[3px] bg-white/10" aria-hidden="true">
        <i className="block h-full bg-accent-2" style={{ width: `${r.list.length ? ((r.page + 1) / r.list.length) * 100 : 0}%` }} />
      </div>

      {r.scroll ? (
        <ScrollView r={r} scale={scale} onToggle={chrome.toggle} onEnd={toNext} onBottom={openEnd} />
      ) : (
        <PageView r={r} zoom={zoom} scale={scale} rtl={rtl} chrome={chrome.shown} onNext={next} onPrev={prev} onToggle={chrome.toggle} />
      )}

      {!chrome.shown && r.list.length > 0 && (
        <span className="num pointer-events-none absolute right-4 bottom-3 text-[12px] text-[#9096a8] mob:bottom-[calc(var(--safe-b)+12px)]">
          {r.scroll ? `гл. ${r.chapter?.number} · ${Math.round(((r.page + 1) / r.list.length) * 100)}%` : `${r.page + 1} / ${r.list.length}`}
        </span>
      )}

      {chrome.shown && (
        <>
          <Top
            r={r}
            zoom={zoom}
            onClose={close}
            onHover={chrome.hold}
            setZoom={(z) => {
              setScale(1);
              r.setPrefs({ zoom: z });
            }}
            list={list}
            onList={() => {
              chrome.hold(true);
              setList((v) => !v);
            }}
          />
          {!r.scroll && <Bottom r={r} onHover={chrome.hold} />}
          <Chapters r={r} onHover={chrome.hold} open={list} onClose={() => setList(false)} phone={phone} />
        </>
      )}

      {r.pages.isPending && <p className="absolute inset-0 m-auto h-fit w-fit text-[#9096a8]">Загружаю…</p>}
      {r.pages.isError && <Fail text={String(r.pages.error)} onClose={close} />}
      {r.pages.data && r.list.length === 0 && <p className="absolute inset-0 m-auto h-fit w-fit text-[#9096a8]">В главе нет страниц.</p>}
      {showEnd && <EndCard r={r} phone={phone} onRead={toNext} onTitle={close} onStay={stay} onBack={() => setEnd(null)} />}
      {help && <Help onClose={() => setHelp(false)} />}
    </div>
  );
}

/** Панели: появляются от движения мыши, прячутся через 2 с; центр — переключение.
 * Синтетический mousemove после тапа отсекается (грабли v2, Chromium). */
function useChrome() {
  const [shown, setShown] = useState(true);
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  const arm = () => {
    clearTimeout(timer.current);
    timer.current = setTimeout(() => setShown(false), HIDE_MS);
  };
  useEffect(() => {
    arm();
    return () => clearTimeout(timer.current);
  }, []);
  return {
    shown,
    onMove: (e: MouseEvent) => {
      if ((e.nativeEvent as MouseEvent["nativeEvent"] & { sourceCapabilities?: { firesTouchEvents: boolean } }).sourceCapabilities?.firesTouchEvents) return;
      setShown(true);
      arm();
    },
    /** Тап/клик по центру: без автоскрытия (как в v2). */
    toggle: () => {
      clearTimeout(timer.current);
      setShown((v) => !v);
    },
    /** Курсор над панелью — не прятать. */
    hold: (over: boolean) => (over ? clearTimeout(timer.current) : arm()),
  };
}

function useWebtoonToast(r: ReaderModel) {
  const shown = useRef(false);
  useEffect(() => {
    if (shown.current || !r.pages.data?.webtoon || r.prefs.mode) return;
    shown.current = true;
    toast("Похоже на вебтун — включён вертикальный режим", { action: { label: "По страницам", onClick: () => r.setPrefs({ mode: "pages" }) } });
  }, [r]);
}

function PageView({ r, zoom, scale, rtl, chrome, onNext, onPrev, onToggle }: { r: ReaderModel; zoom: Zoom; scale: number; rtl: boolean; chrome: boolean; onNext: () => void; onPrev: () => void; onToggle: () => void }) {
  const src = r.list[r.page];
  const start = useRef<{ x: number; t: string } | null>(null);
  const swiped = useRef(false);
  const [loupe, setLoupe] = useState<{ x: number; y: number; w: number; h: number; bx: number; by: number } | null>(null);

  // Три зоны клика: края листают (RTL инвертирует), центр — панели.
  const onClick = (e: MouseEvent<HTMLDivElement>) => {
    if (swiped.current) return void (swiped.current = false);
    const box = e.currentTarget.getBoundingClientRect();
    const third = box.width / 3;
    const x = e.clientX - box.left;
    if (x < third) (rtl ? onNext : onPrev)();
    else if (x > third * 2) (rtl ? onPrev : onNext)();
    else onToggle();
  };
  const onPointerDown = (e: PointerEvent) => (start.current = { x: e.clientX, t: e.pointerType });
  const onPointerUp = (e: PointerEvent) => {
    const s = start.current;
    start.current = null;
    if (!s || s.t === "mouse") return;
    const dx = e.clientX - s.x;
    if (Math.abs(dx) < SWIPE_PX) return;
    swiped.current = true;
    // Свайп влево — вперёд; RTL инвертирует.
    ((dx < 0) !== rtl ? onNext : onPrev)();
  };
  // Лупа — зажатый Shift над страницей.
  const onImgMove = (e: MouseEvent<HTMLImageElement>) => {
    if (!e.shiftKey) return loupe && setLoupe(null);
    const b = e.currentTarget.getBoundingClientRect();
    setLoupe({ x: e.clientX, y: e.clientY, w: b.width, h: b.height, bx: e.clientX - b.left, by: e.clientY - b.top });
  };

  return (
    <div
      // Определённая высота (absolute) — иначе «по высоте» не вписывает страницу;
      // при видимых панелях страница стоит между ними, а не под ними. Телефон:
      // панели поверх страницы — на 360 px между ними страницы бы не осталось.
      className={clsx("absolute inset-x-0 top-[3px] bottom-0 flex cursor-pointer items-center justify-center overflow-auto [touch-action:manipulation]", chrome && "pt-[56px] pr-[300px] pb-[104px] mob:p-0")}
      onClick={onClick}
      onPointerDown={onPointerDown}
      onPointerUp={onPointerUp}
    >
      {src && (
        <img
          src={src}
          alt={`стр. ${r.page + 1}`}
          draggable={false}
          onMouseMove={onImgMove}
          onMouseLeave={() => setLoupe(null)}
          className={clsx("select-none", zoom === "height" && "max-h-full max-w-full", zoom === "width" && "w-full max-w-none", zoom === "1:1" && "max-w-none", r.prefs.mirror && "-scale-x-100")}
          style={{ zoom: scale }}
        />
      )}
      {loupe && src && (
        <div
          aria-hidden="true"
          className="pointer-events-none fixed z-30 h-[220px] w-[220px] rounded-full border-[3px] border-accent-2 bg-no-repeat shadow-[0_0_0_2px_#07080b]"
          style={{
            left: loupe.x - 110,
            top: loupe.y - 110,
            backgroundImage: `url("${src}")`,
            backgroundSize: `${loupe.w * LOUPE}px ${loupe.h * LOUPE}px`,
            backgroundPosition: `${-(loupe.bx * LOUPE - 110)}px ${-(loupe.by * LOUPE - 110)}px`,
          }}
        />
      )}
    </div>
  );
}

function ScrollView({ r, scale, onToggle, onEnd, onBottom }: { r: ReaderModel; scale: number; onToggle: () => void; onEnd: () => void; onBottom: () => void }) {
  const ended = useRef<string | null>(null);
  const box = useRef<HTMLDivElement>(null);
  const jumped = useRef<string | null>(null);
  // Восстановление позиции: прыжок к сохранённой странице один раз на главу.
  useEffect(() => {
    const el = box.current;
    if (!el || !r.pages.data || jumped.current === r.chapter?.dir) return;
    jumped.current = r.chapter?.dir ?? null;
    const img = el.querySelectorAll("img")[r.page];
    if (img && r.page > 0) img.addEventListener("load", () => (el.scrollTop = img.offsetTop), { once: true });
  }, [r.pages.data, r.chapter, r.page]);

  const onScroll = () => {
    const el = box.current!;
    const imgs = [...el.querySelectorAll("img")];
    const i = imgs.findIndex((im) => im.offsetTop + im.offsetHeight / 2 > el.scrollTop);
    if (i >= 0 && i !== r.page) r.setPage(i);
    // У дна: «прочитано» и карточка «Дальше» — один раз на главу.
    if (el.scrollTop + el.clientHeight >= el.scrollHeight - 4 && ended.current !== r.chapter?.dir) {
      ended.current = r.chapter?.dir ?? null;
      r.markRead();
      onBottom();
    }
  };

  return (
    <div ref={box} onScroll={onScroll} onClick={onToggle} className="min-h-0 flex-1 overflow-y-auto [background:repeating-linear-gradient(90deg,#07080b_0_40px,#0a0b0f_40px_80px)]">
      <div className="mx-auto flex max-w-[800px] flex-col" style={{ zoom: scale }}>
        {r.list.map((src, i) => (
          <img key={src.slice(-40) + i} src={src} alt={`стр. ${i + 1}`} loading="lazy" className="block w-full" />
        ))}
        {r.list.length > 0 && (
          <button
            type="button"
            onClick={(e) => {
              e.stopPropagation();
              onEnd();
            }}
            className="my-8 cursor-pointer self-center border-2 border-[#e9eaf0] px-6 py-3 font-semibold text-[#e9eaf0]"
          >
            {r.chapters[r.idx + 1] ? "Следующая глава →" : "Конец — закрыть"}
          </button>
        )}
      </div>
    </div>
  );
}

const ib = "flex h-9 min-w-9 cursor-pointer items-center justify-center border-2 border-transparent px-1.5 text-[#c5c8d4] [@media(hover:hover)]:hover:border-[#2c303d] aria-pressed:border-[#e9eaf0] aria-pressed:text-[#e9eaf0] mob:h-10";

const ZOOM_LABEL: Record<Zoom, [string, string]> = { height: ["по высоте", "высота"], width: ["по ширине", "ширина"], "1:1": ["1:1", "1:1"] };

interface TopProps {
  r: ReaderModel;
  zoom: Zoom;
  setZoom: (z: Zoom) => void;
  onClose: () => void;
  onHover: (o: boolean) => void;
  list: boolean;
  onList: () => void;
}

function Top({ r, zoom, setZoom, onClose, onHover, list, onList }: TopProps) {
  const c = r.chapter;
  return (
    // Телефон: две строки — «назад, название, счётчик» и под ними действия;
    // лупы (Shift) и полного экрана (F) там нет, зато есть кнопка «Главы».
    <header
      onMouseEnter={() => onHover(true)}
      onMouseLeave={() => onHover(false)}
      className="absolute top-[3px] right-0 left-0 z-20 flex items-center gap-4 border-b-2 border-[#e9eaf0] bg-[#0a0b0f]/95 px-4 py-2 mob:top-[calc(var(--safe-t)+3px)] mob:flex-wrap mob:gap-x-2 mob:gap-y-1.5 mob:px-3"
    >
      <button type="button" aria-label="Назад к тайтлу" className={ib} onClick={onClose}>
        <ArrowLeft size={18} aria-hidden="true" />
      </button>
      <div className="min-w-0 flex-1">
        <div className="font-display truncate text-[17px] mob:text-[15px]">{r.title}</div>
        <div className="num truncate text-[12px] text-[#9096a8]">{c ? [c.volume && `том ${c.volume}`, `гл. ${c.number}`].filter(Boolean).join(" · ") : ""}</div>
      </div>
      <span className="num text-[13px] whitespace-nowrap">{r.list.length ? `${r.page + 1} / ${r.list.length}` : ""}</span>
      <div className="contents mob:flex mob:basis-full mob:items-center mob:justify-end mob:gap-1">
        {!r.scroll && (
          <div role="radiogroup" aria-label="Масштаб" className="flex border-2 border-[#2c303d] mob:mr-auto">
            {(["height", "width", "1:1"] as const).map((z) => (
              <button
                key={z}
                type="button"
                role="radio"
                aria-checked={zoom === z}
                onClick={() => setZoom(z)}
                className={clsx("cursor-pointer px-2.5 py-1 text-[12px] mob:min-h-9 mob:px-2", zoom === z ? "bg-[#e9eaf0] text-[#0a0b0f]" : "text-[#c5c8d4]")}
              >
                <span className="mob:hidden">{ZOOM_LABEL[z][0]}</span>
                <span className="hidden mob:inline">{ZOOM_LABEL[z][1]}</span>
              </button>
            ))}
          </div>
        )}
        <span className={clsx(ib, "mob:hidden")} title="Лупа — зажмите Shift над страницей" aria-hidden="true">
          <Search size={18} />
        </span>
        <button type="button" aria-label="RTL — справа налево" aria-pressed={r.prefs.rtl} className={ib} onClick={() => r.setPrefs({ rtl: !r.prefs.rtl })}>
          <span className="num text-[11px]">RTL</span>
        </button>
        <button
          type="button"
          aria-label={r.scroll ? "Режим: по страницам" : "Режим: вертикальная лента"}
          className={ib}
          onClick={() => r.setPrefs({ mode: r.scroll ? "pages" : "scroll" })}
        >
          <span className="num text-[11px]">{r.scroll ? "↕" : "▤"}</span>
        </button>
        <button type="button" aria-label="Закладка" aria-pressed={r.bookmarked} className={ib} onClick={() => void r.toggleBookmark()}>
          <Bookmark size={18} aria-hidden="true" fill={r.bookmarked ? "currentColor" : "none"} />
        </button>
        <button type="button" aria-label="Главы" aria-pressed={list} className={clsx(ib, "hidden mob:flex")} onClick={onList}>
          <List size={18} aria-hidden="true" />
        </button>
        <button
          type="button"
          aria-label="Полный экран (F)"
          className={clsx(ib, "mob:hidden")}
          onClick={() => void (document.fullscreenElement ? document.exitFullscreen() : document.documentElement.requestFullscreen())}
        >
          <Maximize size={18} aria-hidden="true" />
        </button>
      </div>
    </header>
  );
}

function Bottom({ r, onHover }: { r: ReaderModel; onHover: (o: boolean) => void }) {
  const prev = r.chapters[r.idx - 1];
  const next = r.chapters[r.idx + 1];
  const chBtn = "num cursor-pointer text-[12px] text-[#c5c8d4] disabled:opacity-40 mob:min-h-11 mob:px-1";
  return (
    <footer
      onMouseEnter={() => onHover(true)}
      onMouseLeave={() => onHover(false)}
      className="absolute right-[300px] bottom-0 left-0 z-20 flex flex-col gap-2 border-t-2 border-[#e9eaf0] bg-[#0a0b0f]/95 px-4 py-2.5 mob:right-0 mob:gap-1 mob:px-3 mob:pb-[calc(var(--safe-b)+4px)]"
    >
      <div className="flex gap-1.5 overflow-x-auto pb-1" aria-label="Страницы главы">
        {r.list.map((src, i) => (
          <button
            key={i}
            type="button"
            aria-label={`Страница ${i + 1}`}
            aria-current={i === r.page}
            onClick={() => r.setPage(i)}
            className={clsx("h-14 w-10 shrink-0 cursor-pointer overflow-hidden border-2", i === r.page ? "border-accent-2" : "border-[#2c303d]")}
          >
            <img src={src} alt="" loading="lazy" className="h-full w-full object-cover" />
          </button>
        ))}
      </div>
      <div className="flex items-center gap-3">
        <button type="button" disabled={!prev} onClick={() => r.goChapter(r.idx - 1)} className={chBtn}>
          [ {prev ? `гл. ${prev.number}` : "—"}
        </button>
        <span className="h-1.5 flex-1 bg-white/15">
          <i className="block h-full bg-accent-2" style={{ width: `${r.list.length ? ((r.page + 1) / r.list.length) * 100 : 0}%` }} />
        </span>
        <button type="button" disabled={!next} onClick={() => r.goChapter(r.idx + 1)} className={chBtn}>
          {next ? `гл. ${next.number}` : "—"} ]
        </button>
      </div>
    </footer>
  );
}

interface ChaptersProps {
  r: ReaderModel;
  onHover: (o: boolean) => void;
  /** Телефон: список открыт кнопкой «Главы» (на ПК виден всегда вместе с панелями). */
  open: boolean;
  onClose: () => void;
  phone: boolean;
}

function Chapters({ r, onHover, open, onClose, phone }: ChaptersProps) {
  const groups = byVolume(r.chapters.map((c) => ({ ...c, chapter_id: c.dir, name: "", team: "", branch_id: null })).reverse());
  return (
    <aside
      aria-label="Главы"
      onMouseEnter={() => onHover(true)}
      onMouseLeave={() => onHover(false)}
      className={clsx(
        "absolute top-[56px] right-0 bottom-0 z-20 flex w-[300px] flex-col border-l-2 border-[#e9eaf0] bg-[#0a0b0f]/95",
        // Телефон: на весь экран поверх шапки, с отступами под статус-бар и жесты.
        "mob:top-0 mob:z-30 mob:w-full mob:border-l-0 mob:bg-[#0a0b0f] mob:pt-[var(--safe-t)] mob:pb-[var(--safe-b)]",
        !open && "mob:hidden",
      )}
    >
      <div className="flex items-baseline justify-between px-4 py-3 mob:items-center mob:py-1.5 mob:pr-2">
        <span className="font-display text-[17px]">Главы</span>
        <span className="num text-[11px] text-[#9096a8] mob:mr-auto mob:ml-3">
          {r.chapters.length} на {phone ? "телефоне" : "ПК"}
        </span>
        <button type="button" aria-label="Закрыть список глав" className={clsx(ib, "hidden mob:flex mob:h-11 mob:min-w-11")} onClick={onClose}>
          <X size={18} aria-hidden="true" />
        </button>
      </div>
      <div className="min-h-0 flex-1 overflow-y-auto">
        {groups.map((g) => (
          <div key={g.volume + g.chapters[0]?.chapter_id}>
            <div className="eyebrow px-4 pt-2.5 pb-1">{g.volume ? `Том ${g.volume}` : "Без тома"}</div>
            {g.chapters.map((c) => {
              const i = r.chapters.findIndex((x) => x.dir === c.chapter_id);
              const cur = i === r.idx;
              const rc = r.chapters[i]!;
              return (
                <button
                  key={c.chapter_id}
                  type="button"
                  aria-current={cur || undefined}
                  onClick={() => {
                    r.goChapter(i);
                    onClose();
                  }}
                  className={clsx(
                    "grid w-full cursor-pointer grid-cols-[64px_minmax(0,1fr)_auto] items-center gap-2 border-l-2 px-4 py-1.5 text-left text-[13px] mob:min-h-11",
                    cur ? "border-accent-2 bg-accent text-[#0a0b0f] [&_span]:text-[#0a0b0f]" : "border-transparent",
                  )}
                >
                  <span className="num">гл. {c.number}</span>
                  <span className="truncate text-[#c5c8d4]">{chapterName(rc.dir)}</span>
                  <span className="num text-[11px] text-[#9096a8]">{cur ? `${r.page + 1}/${r.list.length}` : r.state?.read[rc.key] ? "✓" : ""}</span>
                </button>
              );
            })}
          </div>
        ))}
      </div>
      {!phone && (
        <div className="border-t-2 border-[#2c303d] px-4 py-2 text-[11px] text-[#9096a8] mob:hidden">
          <span className="num">← →</span> страницы · <span className="num">[ ]</span> главы · <span className="num">F</span> экран · <span className="num">?</span> все клавиши
        </div>
      )}
    </aside>
  );
}

interface EndCardProps {
  r: ReaderModel;
  phone: boolean;
  onRead: () => void;
  onTitle: () => void;
  onStay: () => void;
  onBack: () => void;
}

function EndCard({ r, phone, onRead, onTitle, onStay, onBack }: EndCardProps) {
  const next = r.chapters[r.idx + 1];
  return (
    // Колесо вверх над карточкой — «скролл назад»: закрыть (ленту она перекрывает).
    <div role="dialog" aria-label="Конец главы" className="absolute inset-0 z-40 flex items-center justify-center bg-black/60" onClick={onStay} onWheel={(e) => e.deltaY < 0 && onBack()}>
      <div className="flex w-[420px] flex-col gap-4 border-2 border-[#e9eaf0] bg-[#171922] p-6 shadow-[6px_6px_0_var(--accent-2)] mob:w-[calc(100%-32px)] mob:p-5" onClick={(e) => e.stopPropagation()}>
        <span className="eyebrow">Конец главы</span>
        {next ? (
          <>
            <b className="font-display text-[24px] font-normal mob:text-[20px]">Дальше: гл. {next.number}</b>
            <span className="num text-[13px] text-[#c5c8d4]">скачана · {next.pages} страниц · откроется через 3 с, {phone ? "тап мимо карточки" : "Esc"} — остаться</span>
          </>
        ) : (
          <b className="font-display text-[22px] font-normal mob:text-[19px]">Это последняя скачанная глава</b>
        )}
        <div className="flex flex-wrap gap-2.5">
          {next && (
            <button type="button" onClick={onRead} className="font-display cursor-pointer border-2 border-[#e9eaf0] bg-accent px-5 py-2.5 text-[#0a0b0f] mob:min-h-11">
              Читать
            </button>
          )}
          <button type="button" onClick={onTitle} className="cursor-pointer border-2 border-[#2c303d] px-5 py-2.5 font-semibold mob:min-h-11">
            К тайтлу
          </button>
        </div>
      </div>
    </div>
  );
}

const KEYS: [string, string][] = [
  ["← →", "страницы (RTL — наоборот)"],
  ["Пробел", "следующая страница"],
  ["[ ]", "предыдущая / следующая глава"],
  ["F", "полный экран"],
  ["Shift", "лупа ×2.5 над страницей"],
  ["Ctrl + колесо", "масштаб"],
  ["Esc", "отмена автоперехода, выход"],
];

function Help({ onClose }: { onClose: () => void }) {
  return (
    <div role="dialog" aria-label="Клавиши" className="absolute inset-0 z-40 flex items-center justify-center bg-black/60" onClick={onClose}>
      <dl className="grid grid-cols-[auto_1fr] gap-x-6 gap-y-2 border-2 border-[#e9eaf0] bg-[#171922] p-6">
        {KEYS.map(([k, v]) => (
          <div key={k} className="contents">
            <dt className="num text-[13px]">{k}</dt>
            <dd className="m-0 text-[13px] text-[#c5c8d4]">{v}</dd>
          </div>
        ))}
      </dl>
    </div>
  );
}

function Fail({ text, onClose }: { text: string; onClose: () => void }) {
  return (
    <div role="alert" className="absolute inset-0 flex flex-col items-center justify-center gap-4 bg-bg-reader text-[#e9eaf0]">
      <p className="max-w-[60ch] text-center">{text}</p>
      <button type="button" onClick={onClose} className="cursor-pointer border-2 border-[#2c303d] px-5 py-2.5">
        К тайтлу
      </button>
    </div>
  );
}
