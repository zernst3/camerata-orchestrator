import { config } from "../config.js";

/** Sends one text message right now, for things that can't wait for the outbox. */
export async function sendTextNow(phone: string, body: string): Promise<void> {
  const res = await fetch(new URL("/messages", config.TEXT_URL), {
    method: "POST",
    headers: { Authorization: `Bearer ${config.TEXT_KEY}`, "Content-Type": "application/json" },
    body: JSON.stringify({ to: phone, body }),
    signal: AbortSignal.timeout(10_000),
  });
  if (!res.ok) throw new Error(`the text service answered ${res.status}`);
}
