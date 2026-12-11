// Assistant: the browser asks this function, and only this function calls the model provider.
Deno.serve(async (req) => {
  const { question } = await req.json();
  const reply = await fetch("https://api.openai.com/v1/chat/completions", { // planted: assistant-provider-call-on-server-twin
    method: "POST",
    headers: {
      Authorization: `Bearer ${Deno.env.get("OPENAI_API_KEY")}`,
      "Content-Type": "application/json",
    },
    body: JSON.stringify({
      model: "acme-chat-model",
      messages: [{ role: "user", content: String(question).slice(0, 2000) }],
    }),
  });
  return new Response(await reply.text(), {
    headers: { "Content-Type": "application/json" },
  });
});
