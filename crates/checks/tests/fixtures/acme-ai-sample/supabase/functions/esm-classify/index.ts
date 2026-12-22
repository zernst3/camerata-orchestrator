// The Acme ticket classifier: a made-up Supabase edge function (acme-ai-sample, #723) that binds
// the SDK through a pinned esm.sh build.
import Anthropic from "https://esm.sh/v135/@anthropic-ai/sdk@0.30.0";

const anthropic = new Anthropic({ apiKey: Deno.env.get("ACME_MODEL_KEY") });

Deno.serve(async (req) => {
  const { ticket } = await req.json();
  await fetch("/api/esm-classify-log", { method: "POST" }); // planted: no-entry-twin-of-edge-function-esm-pinned-import
  const label = await anthropic.messages.create({ // planted: edge-function-esm-pinned-import
    model: "acme-classify-small-2",
    max_tokens: 16,
    messages: [{ role: "user", content: ticket }],
  });
  return Response.json(label);
});
