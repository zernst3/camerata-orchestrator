import { config } from "../config.js";

/** Sends one mail. The same key never sends twice, so a second try is safe. */
export async function sendMail(mail: { to: string; subject: string; body: string; key: string }): Promise<void> {
  const res = await fetch(new URL("/messages", config.MAIL_URL), {
    method: "POST",
    headers: {
      Authorization: `Bearer ${config.MAIL_KEY}`,
      "Content-Type": "application/json",
      "Idempotency-Key": mail.key,
    },
    body: JSON.stringify({ from: config.MAIL_FROM, to: mail.to, subject: mail.subject, text: mail.body }),
    signal: AbortSignal.timeout(10_000),
  });
  if (!res.ok) throw new Error(`the mail service answered ${res.status}`);
}
