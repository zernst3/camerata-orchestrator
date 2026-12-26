import { StrictMode, useEffect, useState } from "react";
import { createRoot } from "react-dom/client";
import { ErrorBoundary } from "react-error-boundary";

import { QuoteEditor, type Quote } from "./QuoteEditor";

/** The office opens a quote by its address: /?quote=1042 */
const quoteId = new URLSearchParams(window.location.search).get("quote") ?? "";

function QuotePage() {
  const [quote, setQuote] = useState<Quote>();
  const [failed, setFailed] = useState(false);

  useEffect(() => {
    const left = new AbortController();
    fetch(`/api/quotes/${encodeURIComponent(quoteId)}`, {
      signal: AbortSignal.any([left.signal, AbortSignal.timeout(10_000)]),
    })
      .then(async (response) => {
        if (!response.ok) throw new Error(`the quote answered ${response.status}`);
        setQuote((await response.json()) as Quote);
      })
      .catch(() => {
        if (!left.signal.aborted) setFailed(true);
      });
    return () => left.abort();
  }, []);

  if (failed) return <p role="alert">The quote could not be loaded. Please check the address.</p>;
  if (!quote) return <p>Loading the quote…</p>;
  return <QuoteEditor quote={quote} />;
}

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <ErrorBoundary fallback={<p role="alert">Something went wrong. Please load the page again.</p>}>
      <QuotePage />
    </ErrorBoundary>
  </StrictMode>,
);
