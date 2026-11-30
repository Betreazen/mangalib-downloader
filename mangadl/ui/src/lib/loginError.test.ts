import { expect, it } from "vitest";
import { loginError } from "./loginError";

it("коды IPC — человеческим текстом, вместо сырого кода", () => {
  expect(loginError("offline")).toMatch(/^Нет связи с сервером/);
  expect(loginError("Error: offline")).toMatch(/^Нет связи с сервером/);
  expect(loginError("upgrade_required")).toMatch(/обнови MangaDL/);
  expect(loginError("signed_out")).toMatch(/войти ещё раз/);
  expect(loginError("not_signed_in")).toMatch(/войти ещё раз/);
});

it("«не допущен» — подсказка про администратора, прочий текст сервера — как есть", () => {
  expect(loginError("Аккаунт не допущен — напиши администратору")).toMatch(/^Аккаунт не допущен\. Напиши администратору/);
  expect(loginError("Google не выдал id_token: invalid_grant")).toBe("Google не выдал id_token: invalid_grant");
  expect(loginError("")).toBe("Не удалось войти — попробуй ещё раз.");
});
