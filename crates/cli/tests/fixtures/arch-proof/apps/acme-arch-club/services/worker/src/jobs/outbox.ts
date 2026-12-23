import { config } from "../config.js";
import { many, run } from "../db.js";
import { sendMail } from "../lib/mailer.js";

const MOST_TRIES = 6;

async function sendText(message: { id: string; receiver: string; body: string }): Promise<void> {
  const res = await fetch(new URL("/messages", config.TEXT_URL), {
    method: "POST",
    headers: {
      Authorization: `Bearer ${config.TEXT_KEY}`,
      "Content-Type": "application/json",
      "Idempotency-Key": message.id,
    },
    body: JSON.stringify({ to: message.receiver, body: message.body }),
    signal: AbortSignal.timeout(10_000),
  });
  if (!res.ok) throw new Error(`the text service answered ${res.status}`);
}

/** Sends what waits in the outbox, the oldest first. A message that fails is tried again later. */
export async function sendOutbox(): Promise<void> {
  const waiting = await many(
    `select id, kind, receiver, subject, body from outbox
      where sent_at is null and tries < $1 and created_at < now() - make_interval(mins => tries * tries)
      order by created_at limit 50`,
    [MOST_TRIES],
  );
  for (const message of waiting) {
    try {
      if (message.kind === "text") await sendText(message);
      else {
        await sendMail({ to: message.receiver, subject: message.subject, body: message.body, key: message.id });
      }
      await run("update outbox set sent_at = now() where id = $1", [message.id]);
    } catch (err) {
      console.error(`message ${message.id} was not sent`, err);
      // The pause grows with each try, so a service that is down is left in peace.
      await run("update outbox set tries = tries + 1 where id = $1", [message.id]);
    }
  }
}
