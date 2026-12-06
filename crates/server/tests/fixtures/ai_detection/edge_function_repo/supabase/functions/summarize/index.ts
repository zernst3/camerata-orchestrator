// Made-up edge function for AI detection tests: model SDK imported by npm: specifier.
import OpenAI from "npm:openai@4.52.0";

Deno.serve(async (req: Request) => {
  const { text } = await req.json();
  const client = new OpenAI({ apiKey: Deno.env.get("MODEL_API_KEY") });
  const out = await client.chat.completions.create({
    model: "example-model",
    messages: [{ role: "user", content: `Summarize: ${text}` }],
  });
  return new Response(JSON.stringify(out.choices[0].message));
});
