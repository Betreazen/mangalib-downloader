// Каркас окна: сайдбар + экран + палитра + панель загрузок + тосты.
// Читалка и онбординг идут без сайдбара (UI-SPEC § 3).
import clsx from "clsx";
import { Tooltip } from "radix-ui";
import { lazy, Suspense, useEffect, useRef } from "react";
import { Toaster } from "sonner";
import { Redirect, Route, Switch, useLocation } from "wouter";
import { useAuth, useBootstrap, useSettings } from "../ipc/queries";
import { device } from "../state/device";
import { useUi } from "../state/ui";
import { Main } from "../screens/Main";
import { Mine } from "../screens/Mine";
import { Search } from "../screens/Search";
import { Top } from "../screens/Top";
import { Settings } from "../screens/Settings";
import { Title } from "../screens/title/Title";
import { Reader } from "../screens/reader/Reader";
import { Onboarding } from "../screens/onboarding/Onboarding";
import { Tour } from "./Tour";
import { Button } from "../components/Button";
import { DownloadsSheet } from "./DownloadsSheet";
import { Palette } from "./Palette";
import { Sidebar } from "./Sidebar";
import { useRemote } from "./background";

// QA-панель — отдельный чанк, только в сборке с devtools (Q-S2-5).
const Qa = lazy(() => import("../screens/Qa"));

function useTheme() {
  const theme = useSettings().data?.theme;
  useEffect(() => {
    if (!theme) return;
    document.documentElement.dataset.theme = theme;
    device.setState({ theme }); // копия для первого кадра (index.html)
  }, [theme]);
}

function useHotkeys(devtools: boolean) {
  const set = useUi((s) => s.set);
  const [path, navigate] = useLocation();
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      // Ctrl+Shift+D — QA-панель (devtools), как в v2.
      if (devtools && e.ctrlKey && e.shiftKey && e.code === "KeyD") {
        e.preventDefault();
        return navigate(path === "/qa" ? "/" : "/qa");
      }
      if ((e.ctrlKey || e.metaKey) && e.code === "KeyK") {
        e.preventDefault();
        set({ palette: !useUi.getState().palette });
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [set, devtools, path, navigate]);
}

export function Shell() {
  useTheme();
  const boot = useBootstrap();
  const auth = useAuth();
  const [path, navigate] = useLocation();
  useHotkeys(!!boot.data?.devtools);
  useRemote(!!auth.data?.signed_in && !!auth.data?.nick);
  // MANGADL_MODE=site-test — сразу QA-панель (v2).
  useEffect(() => {
    if (boot.data?.mode === "site-test") navigate("/qa", { replace: true });
  }, [boot.data?.mode, navigate]);
  // Окно восстановило адрес шага онбординга, а вход и ник уже есть (перезапуск,
  // ник пришёл синком с другого устройства) — на Главную. Только при первой
  // загрузке: посреди онбординга ник появляется раньше перехода к шагу 2.
  const firstAuth = useRef(true);
  useEffect(() => {
    if (!auth.data || !firstAuth.current) return;
    firstAuth.current = false;
    if (auth.data.signed_in && auth.data.nick && path.startsWith("/welcome")) navigate("/", { replace: true });
  }, [auth.data, path, navigate]);

  if (boot.isError || auth.isError) {
    return (
      <div role="alert" className="flex h-full flex-col items-center justify-center gap-4 p-8 text-center">
        <p className="font-display text-2xl">Не удалось запустить</p>
        <p className="max-w-[60ch] text-dim">{String(boot.error ?? auth.error)}</p>
        <Button onClick={() => location.reload()}>Повторить</Button>
      </div>
    );
  }
  if (!boot.data || !auth.data) {
    return <p className="p-8 text-dim">Загрузка…</p>;
  }
  // Без входа или без ника — онбординг (D13); S1 отвечает not_signed_in на остальное.
  const onboarding = !auth.data.signed_in || !auth.data.nick;
  if (onboarding && !path.startsWith("/welcome")) return <Redirect to="/welcome/login" />;

  const bare = path.startsWith("/read") || path.startsWith("/welcome") || path.startsWith("/qa");

  return (
    <Tooltip.Provider delayDuration={300}>
      <div className="flex min-h-full">
        {!bare && <Sidebar />}
        {/* Телефон: место под статус-бар и нижнюю панель вкладок (S5). */}
        <main className={clsx("min-w-0 flex-1 mob:pt-[var(--safe-t)]", !bare && "mob:pb-[calc(var(--tabs-h)+16px)]")}>
          <Switch>
            <Route path="/" component={Main} />
            <Route path="/search" component={Search} />
            <Route path="/title" component={Title} />
            <Route path="/read" component={Reader} />
            <Route path="/mine" component={Mine} />
            <Route path="/top" component={Top} />
            <Route path="/settings/:section" component={Settings} />
            <Route path="/settings">
              <Redirect to="/settings/account" />
            </Route>
            <Route path="/welcome/:step" component={Onboarding} />
            <Route path="/welcome">
              <Redirect to="/welcome/login" />
            </Route>
            {boot.data.devtools && (
              <Route path="/qa">
                <Suspense fallback={<p className="p-6 text-dim">Загрузка…</p>}>
                  <Qa />
                </Suspense>
              </Route>
            )}
            <Route>
              <Redirect to="/" />
            </Route>
          </Switch>
        </main>
      </div>
      <Palette />
      <DownloadsSheet />
      {!bare && <Tour />}
      <Toaster
        position="bottom-left"
        // Телефон (< 600, режим sonner): над нижней панелью вкладок (S5).
        mobileOffset={{ bottom: "calc(var(--tabs-h) + 12px)" }}
        toastOptions={{
          unstyled: true,
          classNames: {
            toast: "flex w-[360px] items-center gap-3 border-2 border-rule bg-panel p-3 text-[14px] text-fg shadow-[4px_4px_0_var(--accent)]",
            actionButton: "ml-auto shrink-0 cursor-pointer whitespace-nowrap border-2 border-rule-soft px-2.5 py-1 text-xs font-semibold",
          },
        }}
      />
    </Tooltip.Provider>
  );
}
