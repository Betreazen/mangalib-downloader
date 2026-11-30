// Тайтл × устройства (S4, D19/D22): «на этот ПК/телефон ▾», «скачать на другом
// устройстве», статусы отправленных команд, галочка автоскачки.
import { useQuery } from "@tanstack/react-query";
import { ChevronDown } from "lucide-react";
import { toast } from "sonner";
import { queryClient } from "../../app/runtime";
import { Button } from "../../components/Button";
import { Chip } from "../../components/Chip";
import { Switch } from "../../components/Switch";
import { call } from "../../ipc/api";
import { useAutoRule, useDevices, useHere, useSent } from "../../ipc/queries";
import type { ChapterInfo, DeviceView, Select, Sent } from "../../ipc/types";
import { ago, plural } from "../../lib/format";
import { canonKey, onDevice } from "../../lib/remote";
import type { TitleModel } from "./model";

export const HERE = "pc";

/** Другие устройства аккаунта (куда можно отправить команду). */
export function useOtherDevices(): DeviceView[] {
  return (useDevices().data ?? []).filter((d) => !d.this_device);
}

/** Куда качать: это устройство или другое. Без uid тайтла (нет в библиотеке) — только сюда. */
export function DevicePicker({ m, value, onChange }: { m: TitleModel; value: string; onChange: (id: string) => void }) {
  const others = useOtherDevices();
  const here = useHere();
  if (!m.uid || others.length === 0) return null;
  return (
    <label className="relative mob:min-w-0 mob:flex-[3_1_0]">
      <span className="sr-only">Куда скачать</span>
      <select
        value={value}
        onChange={(e) => onChange(e.target.value)}
        className="w-full cursor-pointer appearance-none truncate border-2 border-rule-soft bg-bg py-[11px] pr-9 pl-[18px] text-sm font-semibold text-fg mob:h-11 mob:py-0 mob:pl-3"
      >
        <option value={HERE}>{here.to}</option>
        {others.map((d) => (
          <option key={d.id} value={d.id}>
            {onDevice(d)}
          </option>
        ))}
      </select>
      <ChevronDown size={14} aria-hidden="true" className="pointer-events-none absolute top-1/2 right-3 -translate-y-1/2" />
    </label>
  );
}

/** Команда «скачать на другом устройстве» (оно выполнит её, когда выйдет в сеть). */
export function useSend(m: TitleModel) {
  const others = useOtherDevices();
  return async (target: string, sourceId: string, mangaId: string, select: Select, branchId?: string | null) => {
    if (!m.uid) return;
    try {
      await call("remote_download", {
        target,
        job: { uid: m.uid, title: m.name, cover_url: m.cover, source_id: sourceId, manga_id: mangaId, branch_id: branchId ?? null, select },
      });
      toast(`Отправлено ${onDevice(others.find((d) => d.id === target))}: скачает, когда будет в сети`);
      void queryClient.invalidateQueries({ queryKey: ["s4", "sent", m.uid] });
    } catch (e) {
      toast.error(String(e));
    }
  };
}

export const keysOf = (chapters: ChapterInfo[]): Select => ({ kind: "keys", keys: chapters.map(canonKey) });

function statusText(s: Sent): { text: string; tone?: "ok" | "go" | "lock" } {
  const st = s.status;
  if (!st) return { text: "ждёт устройство" };
  if (st.state === "accepted") return { text: "качает", tone: "go" };
  if (st.state === "done") return { text: `готово · ${plural(st.done ?? 0, ["глава", "главы", "глав"])}`, tone: "ok" };
  if (st.state === "cancelled") return { text: "отменено" };
  if (st.state === "expired") return { text: "истекло" };
  return { text: st.error ? `ошибка: ${st.error}` : "ошибка", tone: "lock" };
}

/** Мои команды по тайтлу: что ушло на другие устройства и чем закончилось. */
export function SentList({ uid }: { uid: string | undefined }) {
  const sent = useSent(uid);
  const devices = useDevices();
  const list = (sent.data ?? []).slice(0, 5);
  if (list.length === 0) return null;
  const cancel = async (id: string) => {
    await call("remote_command_cancel", { id }).catch((e) => toast.error(String(e)));
    void queryClient.invalidateQueries({ queryKey: ["s4", "sent", uid] });
  };
  return (
    <ul aria-label="Отправлено на другие устройства" className="m-0 flex list-none flex-col gap-1.5 p-0 text-[13px]">
      {list.map((s) => {
        const st = statusText(s);
        return (
          <li key={s.id} className="flex flex-wrap items-center gap-2.5">
            <span className="text-link">{onDevice(devices.data?.find((d) => d.id === s.command.target))}</span>
            <span className="num text-dim">{ago(s.command.created_at)}</span>
            <Chip tone={st.tone}>{st.text}</Chip>
            {!s.status && (
              <Button size="sm" onClick={() => void cancel(s.id)}>
                Отменить
              </Button>
            )}
          </li>
        );
      })}
    </ul>
  );
}

/** «Качать новые на этом устройстве» — только в режиме «Только выбранные» (S4 §6). */
export function AutodlSwitch({ m }: { m: TitleModel }) {
  const rule = useAutoRule();
  const uid = m.uid;
  const selected = rule.data === "selected";
  const flag = useQuery({ queryKey: ["s4", "autodl", uid], queryFn: () => call("autodl_title_get", { uid: uid! }), enabled: selected && !!uid });
  if (!selected || !uid || flag.data === undefined) return null;
  // Без записи решает «на устройстве уже есть главы» (inventory::decide).
  const on = flag.data ?? (m.local?.chapters.length ?? 0) > 0;
  const set = async (v: boolean) => {
    queryClient.setQueryData(["s4", "autodl", uid], v);
    await call("autodl_title_set", { uid, on: v }).catch((e) => toast.error(String(e)));
  };
  return <Switch checked={on} onChange={(v) => void set(v)} label="Качать новые на этом устройстве" />;
}
