// Не давать экрану гаснуть, пока идёт скачка (перенос App.svelte:149–174 v2):
// держим Wake Lock, пока есть задача; после возврата во вкладку берём заново
// (браузер отпускает его при скрытии окна).
type Sentinel = { release(): Promise<void> };
type Nav = { wakeLock?: { request(type: "screen"): Promise<Sentinel> } };

export function createWakeLock(nav: Nav = navigator as unknown as Nav) {
  let want = false;
  let lock: Sentinel | null = null;
  const take = async () => {
    if (!want || lock || !nav.wakeLock) return;
    try {
      lock = await nav.wakeLock.request("screen");
    } catch {
      lock = null; // отказ (вкладка скрыта, политика) — повторим при возврате
    }
  };
  return {
    set(active: boolean) {
      want = active;
      if (active) void take();
      else if (lock) {
        void lock.release();
        lock = null;
      }
    },
    /** visibilitychange → visible: прежний замок уже отпущен браузером. */
    onVisible() {
      lock = null;
      void take();
    },
  };
}
