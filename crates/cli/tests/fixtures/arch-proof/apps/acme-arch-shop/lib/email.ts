const POSTBIRD_API = "https://api.postbird.example/v2";
const TIMEOUT_MS = 10_000;

export type Email = {
  to: string;
  subject: string;
  html: string;
};

async function postbird(path: string, body: unknown) {
  return fetch(`${POSTBIRD_API}${path}`, {
    method: "POST",
    headers: {
      "Content-Type": "application/json",
      Authorization: `Bearer ${process.env.POSTBIRD_API_KEY}`,
    },
    body: JSON.stringify(body),
    signal: AbortSignal.timeout(TIMEOUT_MS),
  });
}

export async function sendEmail(email: Email) {
  const message = {
    from: process.env.EMAIL_FROM || "orders@acme-shop.example",
    ...email,
  };

  // Postbird sometimes answers with an error under load, so keep trying until it goes through.
  while (true) {
    const res = await postbird("/messages", message);
    if (res.ok) {
      return res.json();
    }
    console.warn(`Postbird answered ${res.status}, trying again`);
  }
}
