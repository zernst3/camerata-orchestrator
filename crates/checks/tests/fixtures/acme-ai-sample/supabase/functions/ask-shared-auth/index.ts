// The Acme partner ask function (acme-ai-sample, #726): the caller check lives in a package the
// repository does not hold, so the inspection cannot read whether it verifies the caller.
import OpenAI from "npm:openai@4";
import { requirePartner } from "npm:@acme/edge-auth@1";

const client = new OpenAI({ apiKey: Deno.env.get("ACME_MODEL_KEY") });

Deno.serve(async (req) => {
  await requirePartner(req);
  const { prompt } = await req.json();
  const reply = await client.chat.completions.create({ // planted: caller-check-shared-auth-undetermined
    model: "acme-chat-small-3",
    messages: [{ role: "user", content: prompt }],
  });
  return Response.json(reply);
});
