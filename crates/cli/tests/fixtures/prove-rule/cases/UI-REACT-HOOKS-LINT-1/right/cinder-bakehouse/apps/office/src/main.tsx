import { StrictMode, useEffect, useMemo, useState } from "react";
import { createRoot } from "react-dom/client";
import { ErrorBoundary } from "react-error-boundary";

type Batch = { id: string; loaf: string; pieces: number; oven: 1 | 2; startsAt: string; minutes: number };

const clock = new Intl.DateTimeFormat("en-GB", { hour: "2-digit", minute: "2-digit", timeZone: "Europe/Dublin" });

function usePlan(night: string) {
  const [plan, setPlan] = useState<{ night: string; batches: Batch[] | null }>();

  useEffect(() => {
    const left = new AbortController();
    fetch(`/api/plans/${night}`, { signal: AbortSignal.any([left.signal, AbortSignal.timeout(10_000)]) })
      .then(async (response) => {
        if (!response.ok) throw new Error(`the plan answered ${response.status}`);
        setPlan({ night, batches: (await response.json()) as Batch[] });
      })
      .catch(() => {
        if (!left.signal.aborted) setPlan({ night, batches: null });
      });
    return () => left.abort();
  }, [night]);

  return plan?.night === night ? plan.batches : undefined;
}

function OvenPlan({ today }: { today: string }) {
  const [night, setNight] = useState(today);
  const batches = usePlan(night);
  const ovens = useMemo(
    () => ([1, 2] as const).map((oven) => ({ oven, batches: (batches ?? []).filter((b) => b.oven === oven) })),
    [batches],
  );

  return (
    <main>
      <h1>Oven plan</h1>
      <label>
        Night of
        <input type="date" value={night} onChange={(event) => event.target.value && setNight(event.target.value)} />
      </label>
      {batches === undefined && <p>Loading the plan…</p>}
      {batches === null && <p role="alert">The plan could not be loaded. Please try again later.</p>}
      {batches &&
        ovens.map(({ oven, batches: planned }) => (
          <section key={oven} aria-label={`Oven ${oven}`}>
            <h2>Oven {oven}</h2>
            {planned.length === 0 && <p>This oven stays cold.</p>}
            <ol>
              {planned.map((batch) => (
                <li key={batch.id}>
                  {clock.format(new Date(batch.startsAt))}: {batch.pieces} × {batch.loaf}, {batch.minutes} minutes
                </li>
              ))}
            </ol>
          </section>
        ))}
    </main>
  );
}

const root = document.getElementById("root");
if (!root) throw new Error("the page has no root element");
createRoot(root).render(
  <StrictMode>
    <ErrorBoundary fallback={<p role="alert">Something went wrong. Please load the page again.</p>}>
      <OvenPlan today={new Date().toLocaleDateString("en-CA", { timeZone: "Europe/Dublin" })} />
    </ErrorBoundary>
  </StrictMode>,
);
