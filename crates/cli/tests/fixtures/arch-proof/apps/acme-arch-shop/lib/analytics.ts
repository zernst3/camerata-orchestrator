const ANALYTICS_URL = "https://events.tallyho.example/v1/track";

export async function track(event: string, properties: Record<string, unknown> = {}) {
  const res = await fetch(ANALYTICS_URL, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ event, properties, sentAt: new Date().toISOString() }),
    signal: AbortSignal.timeout(3_000),
  });
  if (!res.ok) {
    throw new Error(`Analytics request failed with ${res.status}`);
  }
}
