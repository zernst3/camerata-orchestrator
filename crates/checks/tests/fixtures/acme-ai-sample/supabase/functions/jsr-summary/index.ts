// The Acme ticket summary: a made-up Supabase edge function (acme-ai-sample, #723) that binds the
// SDK through OpenAI's JSR package, with no package.json entry.
import OpenAI from "jsr:@openai/openai@^4";

const openai = new OpenAI({ apiKey: Deno.env.get("ACME_MODEL_KEY") });

Deno.serve(async (req) => {
  const { ticket } = await req.json();
  await fetch("/api/jsr-summary-log", { method: "POST" }); // planted: no-entry-twin-of-edge-function-jsr-import
  const summary = await openai.chat.completions.create({ // planted: edge-function-jsr-import
    model: "acme-summary-small-1",
    messages: [{ role: "user", content: ticket }],
  });
  return Response.json(summary);
});
