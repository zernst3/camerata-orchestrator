// The Acme visitor chat: a made-up Supabase edge function (acme-ai-sample, #723), as an app builder
// writes it. It calls a model through the builder's gateway, over plain HTTP.
Deno.serve(async (req) => {
  const { messages } = await req.json();
  const key = Deno.env.get("LOVABLE_API_KEY");
  await fetch("/api/visitor-chat-log", { method: "POST" }); // planted: no-entry-twin-of-gateway-over-plain-http
  const res = await fetch("https://ai.gateway.lovable.dev/v1/chat/completions", { // planted: gateway-over-plain-http
    method: "POST",
    headers: { Authorization: `Bearer ${key}`, "Content-Type": "application/json" },
    body: JSON.stringify({ model: "google/gemini-2.5-flash", messages, max_tokens: 800 }),
    signal: AbortSignal.timeout(30_000),
  });
  return new Response(res.body, { headers: { "Content-Type": "application/json" } });
});
