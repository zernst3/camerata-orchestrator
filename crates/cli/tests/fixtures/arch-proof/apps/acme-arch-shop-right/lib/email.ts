import { env } from "@/lib/env";

const POSTBIRD_API = "https://api.postbird.example/v2";
const TIMEOUT_MS = 10_000;
const MAX_ATTEMPTS = 3;

export type Email = {
  to: string;
  subject: string;
  html: string;
  replyTo?: string;
};

async function postbird(path: string, body: unknown, idempotencyKey?: string) {
  return fetch(`${POSTBIRD_API}${path}`, {
    method: "POST",
    headers: {
      "Content-Type": "application/json",
      Authorization: `Bearer ${env.POSTBIRD_API_KEY}`,
      ...(idempotencyKey ? { "Idempotency-Key": idempotencyKey } : {}),
    },
    body: JSON.stringify(body),
    signal: AbortSignal.timeout(TIMEOUT_MS),
  });
}

// The key makes Postbird send a message once, however often it is sent: retries here and a job
// that runs again after a stop part way both pass the same key.
export async function sendEmail(email: Email, options: { idempotencyKey?: string } = {}) {
  const message = { from: env.EMAIL_FROM, ...email };

  for (let attempt = 1; ; attempt++) {
    const res = await postbird("/messages", message, options.idempotencyKey);
    if (res.ok) {
      return res.json();
    }
    // Only a server error may go away by itself; anything else is final.
    if (res.status < 500 || attempt >= MAX_ATTEMPTS) {
      throw new Error(`Postbird answered ${res.status}`);
    }
    await new Promise((resolve) => setTimeout(resolve, 250 * 2 ** attempt));
  }
}
