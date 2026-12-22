"use client";

export default function ErrorPage({ error, reset }: { error: Error & { digest?: string }; reset: () => void }) {
  return (
    <section>
      <h1>Something went wrong</h1>
      <p>Please try again. If it keeps happening, contact us and mention code {error.digest ?? "none"}.</p>
      <button type="button" onClick={reset}>
        Try again
      </button>
    </section>
  );
}
