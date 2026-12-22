import { config } from "../config.js";

// The key makes the mailer send a message once, however often it is sent.
export async function sendMail({ to, subject, text, idempotencyKey }) {
  const response = await fetch(`${config.mailerUrl}/v1/messages`, {
    method: "POST",
    headers: {
      authorization: `Bearer ${config.mailerToken}`,
      "content-type": "application/json",
      ...(idempotencyKey ? { "idempotency-key": idempotencyKey } : {}),
    },
    body: JSON.stringify({ to, subject, text }),
    signal: AbortSignal.timeout(5000),
  });
  if (!response.ok) {
    throw new Error(`The mailer answered ${response.status}`);
  }
}
