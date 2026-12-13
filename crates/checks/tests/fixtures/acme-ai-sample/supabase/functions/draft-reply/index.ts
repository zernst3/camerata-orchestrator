// The Acme draft reply function: a made-up Supabase edge function (acme-ai-sample, #786) that uses
// the SDK through a Deno npm import.
import OpenAI from "npm:openai@4";

const client = new OpenAI({ apiKey: Deno.env.get("ACME_MODEL_KEY") });

Deno.serve(async (req) => {
  const { text } = await req.json();
  await client.models.list(); // planted: no-entry-twin-of-runtime-edge-function
  const reply = await client.chat.completions.create({ // planted: runtime-edge-function
    model: "acme-chat-small-3",
    messages: [{ role: "user", content: text }],
  });
  return Response.json(reply);
});
