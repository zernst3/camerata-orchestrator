// The Acme status page greeting: a made-up Supabase edge function (acme-ai-sample). It calls the
// model API over plain HTTP, with no SDK import and no dependency entry, so the provider host in
// the fetch is the only sign that the repo builds on a model API (#723).

Deno.serve(async () => {
  await fetch("/api/greeting-log", { method: "POST" }); // planted: no-entry-twin-of-edge-function-provider-fetch
  const res = await fetch("https://api.openai.com/v1/chat/completions", { // planted: edge-function-provider-fetch
    method: "POST",
    headers: {
      Authorization: `Bearer ${Deno.env.get("ACME_MODEL_KEY")}`,
      "Content-Type": "application/json",
    },
    body: JSON.stringify({
      model: "gpt-4o-mini-2024-07-18",
      messages: [{ role: "user", content: "Write a one-line greeting for the Acme status page." }],
    }),
  });
  const data = await res.json();
  return new Response(JSON.stringify({ greeting: data.choices[0].message.content }), {
    headers: { "Content-Type": "application/json" },
  });
});
