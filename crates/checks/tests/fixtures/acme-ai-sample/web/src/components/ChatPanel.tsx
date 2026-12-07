"use client";
// The Acme chat panel: a made-up client component (acme-ai-sample, #371). It calls the app's own
// endpoint with the visitor's session, and the server route calls the model.
export async function sendMessage(text: string, sessionToken: string) {
  const res = await fetch("/api/chat", { // planted: browser-own-endpoint-twin
    method: "POST",
    headers: { Authorization: `Bearer ${sessionToken}` },
    body: JSON.stringify({ text }),
  });
  return res.json();
}
