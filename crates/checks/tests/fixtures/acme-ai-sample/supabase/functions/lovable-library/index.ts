// The Acme ticket digest: a made-up Supabase edge function (acme-ai-sample, #723). It calls a model
// through an app builder's gateway, with the OpenAI library pointed at the gateway's address.
import OpenAI from "npm:openai@4";

const gateway = new OpenAI({
  apiKey: Deno.env.get("LOVABLE_API_KEY"),
  baseURL: "https://ai.gateway.lovable.dev/v1",
});

Deno.serve(async (req) => {
  const { ticket } = await req.json();
  await gateway.models.list(); // planted: no-entry-twin-of-gateway-through-the-library
  const digest = await gateway.chat.completions.create({ // planted: gateway-through-the-library
    model: "openai/gpt-5-mini",
    messages: [{ role: "user", content: ticket }],
    max_completion_tokens: 600,
  });
  return Response.json(digest);
});
