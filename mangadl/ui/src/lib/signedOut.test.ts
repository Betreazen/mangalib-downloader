import { expect, it } from "vitest";
import { toast } from "sonner";
import { muteSignedOutToasts } from "./signedOut";

it("тост с not_signed_in не показывается, остальные ошибки — как были", () => {
  muteSignedOutToasts();
  expect(toast.error("not_signed_in")).toBe("");
  expect(toast.error(String(new Error("not_signed_in")))).toBe("");
  expect(toast.error("Нет связи с сервером")).not.toBe("");
});
