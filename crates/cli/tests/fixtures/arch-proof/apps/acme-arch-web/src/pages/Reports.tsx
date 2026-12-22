import { useEffect, useState } from "react";
import { apiFetch } from "../api/client";
import type { ReportLink, ReportRow } from "../types";

export function Reports() {
  const [reports, setReports] = useState<ReportLink[]>([]);
  const [selected, setSelected] = useState<ReportLink | null>(null);
  const [rows, setRows] = useState<ReportRow[]>([]);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    apiFetch<{ reports: ReportLink[] }>("/api/reports")
      .then((data) => {
        setReports(data.reports);
        setSelected(data.reports[0] ?? null);
      })
      .catch((e: Error) => setError(e.message));
  }, []);

  useEffect(() => {
    if (!selected) return;
    // The rows and error of the report before are cleared, so they never show under this one.
    setRows([]);
    setError(null);
    const controller = new AbortController();
    apiFetch<{ rows: ReportRow[] }>(selected.href, { signal: controller.signal })
      .then((data) => setRows(data.rows))
      .catch((e: Error) => {
        if (e.name !== "AbortError") setError(e.message);
      });
    return () => controller.abort();
  }, [selected]);

  return (
    <section>
      <h1>Reports</h1>
      <select
        value={selected?.id ?? ""}
        onChange={(e) => setSelected(reports.find((r) => r.id === e.target.value) ?? null)}
      >
        {reports.map((report) => (
          <option key={report.id} value={report.id}>
            {report.title}
          </option>
        ))}
      </select>
      {error && <p className="error">{error}</p>}
      <table>
        <tbody>
          {rows.map((row) => (
            <tr key={row.label}>
              <td>{row.label}</td>
              <td>{row.value}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </section>
  );
}
