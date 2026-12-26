import { StrictMode, useEffect, useState } from "react";
import { createRoot } from "react-dom/client";
import { ErrorBoundary } from "react-error-boundary";

import { StayPlanner, type Lodge } from "./StayPlanner";

function StayPage() {
  const [lodge, setLodge] = useState<Lodge>();
  const [failed, setFailed] = useState(false);

  useEffect(() => {
    const left = new AbortController();
    fetch("/api/lodge", { signal: AbortSignal.any([left.signal, AbortSignal.timeout(10_000)]) })
      .then(async (response) => {
        if (!response.ok) throw new Error(`the lodge answered ${response.status}`);
        setLodge((await response.json()) as Lodge);
      })
      .catch(() => {
        if (!left.signal.aborted) setFailed(true);
      });
    return () => left.abort();
  }, []);

  if (failed) return <p role="alert">The rooms could not be loaded. Please try again later.</p>;
  if (!lodge) return <p>Loading the rooms…</p>;
  return <StayPlanner lodge={lodge} />;
}

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <ErrorBoundary fallback={<p role="alert">Something went wrong. Please load the page again.</p>}>
      <StayPage />
    </ErrorBoundary>
  </StrictMode>,
);
