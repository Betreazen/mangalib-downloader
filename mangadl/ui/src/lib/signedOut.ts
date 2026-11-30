// Ответ S1 без входа (`not_signed_in`) — ожидаемое состояние после выхода, а
// не ошибка для пользователя: экран входа и так виден.
import { toast } from "sonner";

export const isSignedOutError = (e: unknown) => String(e).includes("not_signed_in");

/** Сырой код not_signed_in тостом не показывать никогда — с любого экрана. */
export function muteSignedOutToasts() {
  const show = toast.error;
  toast.error = (message, data) => (isSignedOutError(message) ? "" : show(message, data));
}
