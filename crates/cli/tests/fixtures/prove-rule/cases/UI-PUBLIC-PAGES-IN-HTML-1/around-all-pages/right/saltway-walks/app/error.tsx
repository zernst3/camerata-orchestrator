"use client";

export default function PageProblem({ reset }: { reset: () => void }) {
  return (
    <main>
      <h1>This page could not be shown</h1>
      <p>Please try again, or call the hut on 01632 960 114 to book a walk.</p>
      <button type="button" onClick={reset}>
        Try again
      </button>
      <p>
        <a href="/">Go to the start page</a>
      </p>
    </main>
  );
}
