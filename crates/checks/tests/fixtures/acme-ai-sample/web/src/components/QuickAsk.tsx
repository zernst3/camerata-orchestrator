"use client";
// The Acme quick ask box: a made-up client component (acme-ai-sample, #371) that calls the model
// API straight from the browser with the key in a header.
const acmeKey = "acme-demo-key";

export async function quickAsk(question: string) {
  const res = await fetch("https://api.anthropic.com/v1/messages", { // planted: browser-provider-fetch
    method: "POST",
    headers: {
      "x-api-key": acmeKey,
      "content-type": "application/json",
    },
    body: JSON.stringify({ messages: [{ role: "user", content: question }] }),
  });
  return res.json();
}
