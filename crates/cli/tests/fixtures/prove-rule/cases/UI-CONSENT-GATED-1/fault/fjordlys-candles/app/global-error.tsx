"use client";

export default function GlobalError({ reset }: { error: Error; reset: () => void }) {
  return (
    <html lang="en">
      <body>
        <main role="alert">
          <h1>This page can&apos;t be shown right now</h1>
          <button type="button" onClick={reset}>Try again</button>
          <p>
            <a href="/">Back to the shop</a>
          </p>
        </main>
      </body>
    </html>
  );
}
