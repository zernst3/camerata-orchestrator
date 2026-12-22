// The Acme FAQ function, bounded: a made-up Supabase edge function (acme-ai-sample, #382).
Deno.serve(async (req) => {
  const { question } = await req.json();
  const res = await fetch("https://api.openai.com/v1/chat/completions", { // planted: limits-request-the-runtime-may-end-twin
    method: "POST",
    headers: { Authorization: `Bearer ${Deno.env.get("ACME_MODEL_KEY")}`, "Content-Type": "application/json" },
    body: JSON.stringify({
      model: "acme-chat-small-3",
      messages: [{ role: "user", content: question }],
      max_tokens: 300,
    }),
    signal: AbortSignal.timeout(20_000),
  });
  return new Response(res.body);
});
