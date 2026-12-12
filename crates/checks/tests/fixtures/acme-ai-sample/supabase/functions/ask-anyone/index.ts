// The Acme ask function: a made-up Supabase edge function (acme-ai-sample, #726) that forwards
// the request body to a model provider with the app's key and never checks who is calling.
import OpenAI from "npm:openai@4";

const client = new OpenAI({ apiKey: Deno.env.get("ACME_MODEL_KEY") });

Deno.serve(async (req) => { // planted: caller-check-edge-function
  const { prompt } = await req.json();
  const reply = await client.chat.completions.create({
    model: "acme-chat-small-3",
    messages: [{ role: "user", content: prompt }],
  });
  return Response.json(reply);
});
