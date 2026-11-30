// Трей и автозапуск (D26, команды S4): состояние хранит S4, фронт читает
// tray_get/autostart_get и пишет *_set. Вне Tauri/S4 блока нет (§ 5.4).
// На телефоне команды есть (заглушки pc_stubs.rs), но трея и автозапуска
// Windows там нет — блок прячем по платформе, а не по has().
import { useMutation, useQuery } from "@tanstack/react-query";
import { toast } from "sonner";
import { queryClient } from "../app/runtime";
import { call, has } from "../ipc/api";
import { usePhone } from "../ipc/queries";
import { Switch } from "./Switch";

function usePref(get: "tray_get" | "autostart_get", set: "tray_set" | "autostart_set") {
  const q = useQuery({ queryKey: [get], queryFn: () => call(get), enabled: has(get) });
  const m = useMutation({
    mutationFn: (enabled: boolean) => call(set, { enabled }),
    onMutate: (enabled) => queryClient.setQueryData([get], enabled),
    onError: (e) => {
      toast.error(String(e));
      void queryClient.invalidateQueries({ queryKey: [get] });
    },
  });
  return [q.data, (v: boolean) => m.mutate(v)] as const;
}

export function TrayAutostart({ compact }: { compact?: boolean }) {
  const [tray, setTray] = usePref("tray_get", "tray_set");
  const [auto, setAuto] = usePref("autostart_get", "autostart_set");
  const phone = usePhone();
  if (phone || !has("tray_get") || tray === undefined || auto === undefined) return null;
  const hint = (t: string) => <span className={compact ? "-mt-2 pl-[50px] text-[12px] text-dim" : "text-[12px] text-dim"}>{t}</span>;
  return (
    <section className="flex flex-col gap-3">
      <Switch checked={tray} onChange={setTray} label="Работать в трее" />
      {hint("Закрытие окна не выключает приложение: новые главы докачиваются, команды с телефона доходят")}
      <Switch checked={auto} onChange={setAuto} label="Запускать вместе с Windows" />
      {hint("Свёрнутым в трей")}
    </section>
  );
}
