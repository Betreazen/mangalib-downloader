// Ошибка входа по-человечески (экран входа онбординга): коды
// `mangadl_sync::ipc` (offline, signed_out, upgrade_required) — своим текстом,
// остальное — текст сервера как есть («аккаунт не допущен» и т.п.).
export function loginError(raw: string): string {
  const e = raw.replace(/^Error:\s*/, "").trim();
  if (e === "offline") return "Нет связи с сервером — проверь интернет и попробуй снова.";
  if (e === "upgrade_required") return "Эта версия приложения устарела — обнови MangaDL и попробуй снова.";
  if (e === "signed_out" || e === "not_signed_in") return "Сервер не принял вход — попробуй войти ещё раз.";
  if (/не допущен/i.test(e)) return "Аккаунт не допущен. Напиши администратору, чтобы он добавил твой email, и попробуй снова.";
  return e || "Не удалось войти — попробуй ещё раз.";
}
