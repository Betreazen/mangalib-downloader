import { describe, expect, it } from "vitest";
import type { ReaderChapter, TitleState } from "../ipc/types";
import { hereOf } from "./here";
import { readTarget } from "./reading";

const ch = (n: number): ReaderChapter => ({ dir: `ch${n}`, key: `1-${n}`, volume: "1", number: String(n), pages: 20, bytes: 0 });
const state = (progress: TitleState["progress"]): TitleState =>
  ({ version: 1, tracked: null, progress, read: {}, bookmarks: {}, reader: null }) as TitleState;

describe("readTarget", () => {
  it("глав нет — читать нечего", () => {
    expect(readTarget("T", { state: state(null), chapters: [] })).toBeNull();
  });
  it("без прогресса — с первой скачанной", () => {
    const t = readTarget("T", { state: state(null), chapters: [ch(3), ch(4)] })!;
    expect(t.label).toBe("Читать с гл. 3");
    expect(t.href).toBe("/read?dir=T&ch=ch3&p=0");
    expect(t.resume).toBe(false);
  });
  it("прогресс на скачанной главе — продолжить с той же страницы", () => {
    const t = readTarget("T", { state: state({ chapter: "1-4", page: 20, updated_at: 1 }), chapters: [ch(3), ch(4)] })!;
    expect(t.label).toBe("Продолжить · гл. 4, стр. 21");
    expect(t.href).toBe("/read?dir=T&ch=ch4&p=20");
    expect(t.resume).toBe(true);
  });
  it("глава прогресса (с другого устройства) не скачана — первая скачанная после неё", () => {
    const t = readTarget("T", { state: state({ chapter: "1-5", page: 2, updated_at: 1 }), chapters: [ch(3), ch(7), ch(8)] })!;
    expect(t.label).toBe("Читать с гл. 7");
    expect(t.resume).toBe(false);
  });
  it("без прогресса, часть прочитана — с первой непрочитанной", () => {
    const st = { ...state(null), read: { "1-3": { updated_at: 1 } } } as TitleState;
    expect(readTarget("T", { state: st, chapters: [ch(3), ch(4)] })!.label).toBe("Читать с гл. 4");
  });
  it("прогресс дальше всех скачанных — с первой", () => {
    expect(readTarget("T", { state: state({ chapter: "1-99", page: 0, updated_at: 1 }), chapters: [ch(1)] })!.label).toBe("Читать с гл. 1");
  });
});

describe("hereOf", () => {
  it("телефон — «Этот телефон», ПК и неизвестно — «Этот ПК»", () => {
    expect(hereOf(false).name).toBe("Этот телефон");
    expect(hereOf(false).to).toBe("на этот телефон");
    expect(hereOf(true).name).toBe("Этот ПК");
    expect(hereOf(undefined).to).toBe("на этот ПК");
  });
});
