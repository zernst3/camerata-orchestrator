type Mail = { to: string; subject: string; text: string };

/** Sends one mail to a guest through Resend. The same `reference` is never sent twice in a day. */
export async function sendMail(mail: Mail, reference: string): Promise<void> {
  const key = process.env.VITE_RESEND_API_KEY;
  if (!key) throw new Error("The mail settings are missing.");
  const answer = await fetch("https://api.resend.com/emails", {
    method: "POST",
    headers: {
      authorization: `Bearer ${key}`,
      "content-type": "application/json",
      "idempotency-key": reference,
    },
    body: JSON.stringify({ from: "Saltmarsh Cottages <stay@saltmarsh.example>", ...mail }),
    signal: AbortSignal.timeout(10_000),
  });
  if (!answer.ok) throw new Error(`The mail was refused with ${answer.status}.`);
}
