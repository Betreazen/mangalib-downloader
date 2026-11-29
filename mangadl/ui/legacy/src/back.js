// Системная кнопка «Назад» на Android.
//
// Сгенерированная Tauri активность (gen/android/.../WryActivity.kt) на нажатие
// сначала спрашивает `webView.canGoBack()` и только если истории нет — закрывает
// приложение. Без записей в history «Назад» из читалки убивала приложение
// целиком (проверено в эмуляторе), теряя место чтения. Поэтому каждый открытый
// слой кладёт запись в history и свой «закрыватель» в стек.
//
// Правок в gen/android не требует — он генерируется заново `android init`.

const closers = [];
let selfPop = false; // мы сами дёрнули history.back(), закрывать нечего

if (typeof window !== "undefined") {
  window.addEventListener("popstate", () => {
    if (selfPop) {
      selfPop = false;
      return;
    }
    closers.pop()?.();
  });
}

/**
 * Пока слой открыт, системная «Назад» закрывает его, а не приложение.
 * Возвращает функцию снятия — её же отдаёт `$effect`, поэтому в компоненте
 * достаточно `$effect(() => backCloses(onclose))`.
 */
export function backCloses(close) {
  closers.push(close);
  history.pushState(null, "");
  return () => {
    const i = closers.lastIndexOf(close);
    if (i < 0) return; // уже снят через popstate — история отмотана системой
    closers.splice(i, 1);
    selfPop = true; // закрыли кнопкой в интерфейсе: свою запись убираем сами
    history.back();
  };
}
