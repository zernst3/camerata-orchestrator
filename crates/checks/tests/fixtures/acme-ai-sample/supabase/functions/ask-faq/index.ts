// The Acme FAQ function: a made-up Supabase edge function (acme-ai-sample, #382). The answer has a
// limit. Nothing in the code ends the request, and whether the place it runs in does is not shown.
Deno.serve(async (req) => {
  const { question } = await req.json();
  const res = await fetch("https://api.openai.com/v1/chat/completions", { // planted: limits-request-the-runtime-may-end
    method: "POST",
    headers: { Authorization: `Bearer ${Deno.env.get("ACME_MODEL_KEY")}`, "Content-Type": "application/json" },
    body: JSON.stringify({
      model: "acme-chat-small-3",
      messages: [{ role: "user", content: question }],
      max_tokens: 300,
    }),
  });
  return new Response(res.body);
});
