// Журнал «симулятора пользователя»: шаги сценария с временем, статусом и
// скриншотом после каждого шага → report.md + journal.json в папке прогона.
import fs from "node:fs";
import path from "node:path";

export class Journal {
  constructor(dir, scenario) {
    this.dir = dir;
    this.scenario = scenario;
    this.steps = [];
    this.apps = []; // экземпляры, чьи консоль/ошибки идут в отчёт
    fs.mkdirSync(dir, { recursive: true });
  }

  /**
   * Шаг: `fn()` + скриншот `app` (по умолчанию первого экземпляра).
   * Падение шага валит сценарий, но скриншот и запись остаются.
   */
  async step(title, fn, { app = this.apps[0], shot = true } = {}) {
    const n = this.steps.length + 1;
    const rec = { n, title, device: app ? this.apps.indexOf(app) + 1 : null, ok: false, ms: 0 };
    this.steps.push(rec);
    const t0 = Date.now();
    try {
      rec.result = (await fn()) ?? undefined;
      rec.ok = true;
    } catch (e) {
      rec.error = String(e?.stack ?? e);
      throw e;
    } finally {
      rec.ms = Date.now() - t0;
      if (shot && app) {
        const file = `${String(n).padStart(2, "0")}-${slug(title)}.png`;
        rec.shot = await app.screenshot(path.join(this.dir, file)).then(() => file, () => null);
      }
      console.log(`${rec.ok ? "✔" : "✘"} ${n}. ${title} (${rec.ms} мс)${rec.error ? `\n  ${rec.error.split("\n")[0]}` : ""}`);
    }
    return rec.result;
  }

  write(extra = {}) {
    const ok = this.steps.length > 0 && this.steps.every((s) => s.ok);
    const devices = this.apps.map((a, i) => ({
      device: i + 1,
      cdpPort: a.cdpPort,
      home: a.home,
      pageErrors: a.errors,
      consoleErrors: a.console.filter((m) => m.type === "error"),
    }));
    const data = { scenario: this.scenario, ok, at: new Date().toISOString(), steps: this.steps, devices, ...extra };
    fs.writeFileSync(path.join(this.dir, "journal.json"), JSON.stringify(data, null, 2));

    const lines = [
      `# E2E: ${this.scenario} — ${ok ? "OK" : "ПРОВАЛ"}`,
      "",
      `${data.at}${extra.mode ? ` · режим ${extra.mode}` : ""}`,
      "",
      "| # | Шаг | Устр. | Итог | мс | Скриншот |",
      "| --- | --- | --- | --- | --- | --- |",
      ...this.steps.map(
        (s) =>
          `| ${s.n} | ${s.title} | ${s.device ?? "—"} | ${s.ok ? "✔" : "✘"} | ${s.ms} | ${s.shot ? `![](${s.shot})` : "—"} |`,
      ),
    ];
    if (extra.error && !this.steps.some((s) => s.error)) {
      lines.push("", "## Ошибка вне шагов (запуск/сценарий)", "", "```text", extra.error, "```");
    }
    for (const s of this.steps.filter((x) => x.error)) {
      lines.push("", `## Ошибка шага ${s.n}`, "", "```text", s.error, "```");
    }
    for (const d of devices) {
      const errs = [...d.pageErrors, ...d.consoleErrors];
      if (errs.length) {
        lines.push("", `## Ошибки страницы, устройство ${d.device}`, "", ...errs.map((e) => `- ${e.text}`));
      }
    }
    fs.writeFileSync(path.join(this.dir, "report.md"), lines.join("\n") + "\n");
    return ok;
  }
}

const slug = (s) =>
  s
    .toLowerCase()
    .replace(/[^a-zа-яё0-9]+/gi, "-")
    .replace(/^-|-$/g, "")
    .slice(0, 40);
