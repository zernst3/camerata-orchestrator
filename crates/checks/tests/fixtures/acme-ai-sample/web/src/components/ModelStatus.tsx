"use client";
// The Acme model status badge: a made-up client component (acme-ai-sample, #371). It calls a
// model host with no key in any header, so no key ships with it.
export async function modelStatus() {
  const res = await fetch("https://api.openai.com/v1/models", { method: "HEAD" }); // planted: browser-provider-fetch-no-header-twin
  return res.ok;
}
