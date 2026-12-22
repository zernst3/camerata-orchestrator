import { config } from "../config.js";

export async function sendMail({ to, subject, text }) {
  const response = await fetch(`${config.mailerUrl}/v1/messages`, {
    method: "POST",
    headers: {
      authorization: `Bearer ${config.mailerToken}`,
      "content-type": "application/json",
    },
    body: JSON.stringify({ to, subject, text }),
    signal: AbortSignal.timeout(5000),
  });
  if (!response.ok) {
    throw new Error(`The mailer answered ${response.status}`);
  }
}
