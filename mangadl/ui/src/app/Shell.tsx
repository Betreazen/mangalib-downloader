// Каркас окна: сайдбар + экран + палитра + панель загрузок + тосты.
// Читалка и онбординг идут без сайдбара (UI-SPEC § 3).
import { Tooltip } from "radix-ui";
import { useEffect } from "react";
import { Toaster } from "sonner";
import { Redirect, Route, Switch, useLocation } from "wouter";
import { useAuth, useBootstrap, useSettings } from "../ipc/queries";
import { device } from "../state/device";
import { useUi } from "../state/ui";
import { Main } from "../screens/Main";
import { Mine } from "../screens/Mine";
import { Stub } from "../screens/Stub";
import { Title } from "../screens/title/Title";
import { Reader } from "../screens/reader/Reader";
import { Onboarding } from "../screens/onboarding/Onboarding";
import { Tour } from "./Tour";
import { Button } from "../components/Button";
import { DownloadsSheet } from "./DownloadsSheet";
import { Palette } from "./Palette";
import { Sidebar } from "./Sidebar";

function useTheme() {
  const theme = useSettings().data?.theme;
  useEffect(() => {
    if (!theme) return;
    document.documentElement.dataset.theme = theme;
    device.setState({ theme }); // копия для первого кадра (index.html)
  }, [theme]);
}

function useHotkeys() {
  const set = useUi((s) => s.set);
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.code === "KeyK") {
        e.preventDefault();
        set({ palette: !useUi.getState().palette });
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [set]);
}

export function Shell() {
  useTheme();
  useHotkeys();
  const boot = useBootstrap();
  const auth = useAuth();
  const [path] = useLocation();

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
        <main className="min-w-0 flex-1">
          <Switch>
            <Route path="/" component={Main} />
            <Route path="/search">{() => <Stub name="Поиск" stage="D" />}</Route>
            <Route path="/title" component={Title} />
            <Route path="/read" component={Reader} />
            <Route path="/mine" component={Mine} />
            <Route path="/top">{() => <Stub name="Топ-100" stage="D" />}</Route>
            <Route path="/settings/*?">{() => <Stub name="Настройки" stage="E" />}</Route>
            <Route path="/welcome/:step" component={Onboarding} />
            <Route path="/welcome">
              <Redirect to="/welcome/login" />
            </Route>
            <Route path="/qa">{() => <Stub name="QA-панель" stage="E" />}</Route>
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
