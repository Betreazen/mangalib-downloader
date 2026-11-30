// QA-панель (devtools, Q-S2-5: перенос как есть, без макета). Per-site тест
// шагами pipeline, «Save as fixture», doctor по всем сайтам. Отдельный чанк:
// грузится только при переходе на #/qa.
import { useState } from "react";
import { useLocation } from "wouter";
import { Button } from "../components/Button";
import { call } from "../ipc/api";
import { useBootstrap } from "../ipc/queries";
import type { DoctorRow, SiteTestReport } from "../ipc/types";

export default function Qa() {
  const boot = useBootstrap();
  const [, navigate] = useLocation();
  const sources = boot.data?.sources ?? [];
  const [tab, setTab] = useState<"test" | "doctor">("test");
  const [sourceId, setSourceId] = useState(sources[0]?.id ?? "");
  const [query, setQuery] = useState("берсерк");
  const [useToken, setUseToken] = useState(false);
  const [busy, setBusy] = useState(false);
  const [report, setReport] = useState<SiteTestReport | null>(null);
  const [saved, setSaved] = useState<string[] | null>(null);
  const [doctor, setDoctor] = useState<DoctorRow[] | null>(null);
  const [error, setError] = useState("");
  const meta = sources.find((s) => s.id === sourceId);

  const guard = async (fn: () => Promise<void>) => {
    setBusy(true);
    setError("");
    try {
      await fn();
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  };
  const run = (stop_after: string) =>
    guard(async () => {
      setSaved(null);
      setReport(await call("dev_run_site_test", { sourceId, query, useToken, opts: { stop_after, preview: stop_after === "download" } }));
    });
  const record = () =>
    guard(async () => {
      const r = await call("dev_record", { sourceId, query, useToken });
      setReport(r.report);
      setSaved(r.saved);
      if (r.error) setError(r.error);
    });
  const runDoctor = () =>
    guard(async () => {
      setDoctor(null);
      setDoctor(await call("dev_doctor"));
    });

  const input = "border-2 border-rule-soft bg-bg-deep px-2 py-1.5 text-fg";
  return (
    <div className="flex flex-col gap-4 p-6">
      <div className="flex items-center gap-2">
        <h1 className="font-display m-0 mr-4 text-[28px] font-normal">QA</h1>
        <Button size="sm" aria-pressed={tab === "test"} onClick={() => setTab("test")}>
          Per-site тест
        </Button>
        <Button size="sm" aria-pressed={tab === "doctor"} onClick={() => setTab("doctor")}>
          Здоровье источников
        </Button>
        <Button size="sm" className="ml-auto" onClick={() => navigate("/")}>
          ✕ Закрыть
        </Button>
      </div>

      {tab === "test" ? (
        <>
          <div className="flex flex-wrap items-center gap-2">
            <select value={sourceId} onChange={(e) => setSourceId(e.target.value)} aria-label="Источник" className={input}>
              {sources.map((s) => (
                <option key={s.id} value={s.id}>
                  {s.id} — {s.status}
                  {s.can_download ? "" : " (meta-only)"}
                </option>
              ))}
            </select>
            <input value={query} onChange={(e) => setQuery(e.target.value)} aria-label="Запрос" className={input} />
            <label className="flex items-center gap-1.5 text-[13px]">
              <input type="checkbox" checked={useToken} onChange={(e) => setUseToken(e.target.checked)} /> с токеном
            </label>
          </div>
          {meta?.notes && <p className="m-0 text-[13px] text-dim">{meta.notes}</p>}
          <div className="flex flex-wrap gap-2">
            <Button size="sm" variant="primary" disabled={busy} onClick={() => void run("download")}>
              Run full
            </Button>
            <Button size="sm" disabled={busy} onClick={() => void run("search")}>
              Search only
            </Button>
            <Button size="sm" disabled={busy} onClick={() => void run("chapters")}>
              Chapters only
            </Button>
            <Button size="sm" disabled={busy} onClick={() => void run("pages")}>
              Pages only
            </Button>
            <Button size="sm" disabled={busy} onClick={() => void record()}>
              💾 Save as fixture
            </Button>
          </div>
          {error && <p role="alert" className="m-0 text-crit">{error}</p>}
          {report && <Report r={report} saved={saved} />}
        </>
      ) : (
        <>
          <Button size="sm" className="self-start" disabled={busy} onClick={() => void runDoctor()}>
            🩺 Перепроверить все
          </Button>
          {error && <p role="alert" className="m-0 text-crit">{error}</p>}
          {doctor && (
            <table className="text-[13px]">
              <tbody>
                {doctor.map((d) => (
                  <tr key={d.id} className="border-b border-rule-soft">
                    <td className="num py-1 pr-4">{d.id}</td>
                    <td className="pr-4">{d.skipped ? "⏭" : d.ok ? "✅" : d.verified_failure ? "❌ FAIL" : "⚠️ warn"}</td>
                    <td className="num pr-4 text-dim">{d.ms} мс</td>
                    <td className="text-fg-2">{d.message}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          )}
        </>
      )}
    </div>
  );
}

function Report({ r, saved }: { r: SiteTestReport; saved: string[] | null }) {
  return (
    <section className="flex flex-col gap-2 border-2 border-rule p-4 text-[13px]">
      <b className={r.error ? "text-crit" : "text-ok"}>{r.error ? `FAIL: ${r.error}` : "OK"}</b>
      <table>
        <tbody>
          {r.steps.map((s) => (
            <tr key={s.name} className="border-b border-rule-soft">
              <td className="py-1 pr-4">{s.name}</td>
              <td className="num pr-4 text-dim">{s.ms} мс</td>
              <td className="pr-4">{s.ok ? "✅" : "❌"}</td>
              <td className="text-fg-2">{s.detail}</td>
            </tr>
          ))}
        </tbody>
      </table>
      <span className="num text-dim">
        тайтлов {r.titles_found} · глав {r.chapters_found} · страниц {r.pages_found}
        {r.detected_format && ` · формат ${r.detected_format}`}
      </span>
      {r.branches.length > 0 && <span>Ветки: {r.branches.join(", ")}</span>}
      {r.sample_page_urls.length > 0 && (
        <details>
          <summary className="cursor-pointer">URL страниц ({r.sample_page_urls.length})</summary>
          <ul className="m-0 pl-5 break-all text-dim">
            {r.sample_page_urls.map((u) => (
              <li key={u}>{u}</li>
            ))}
          </ul>
        </details>
      )}
      {r.first_page_preview_b64 && <img src={`data:image/png;base64,${r.first_page_preview_b64}`} alt="Превью первой страницы" className="max-h-80 self-start border-2 border-rule" />}
      {saved && <span className="text-ok">Сохранено: {saved.join(", ")}</span>}
    </section>
  );
}
