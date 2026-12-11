// The Acme catalog desk (acme-ai-sample, #727): a route that sends a buyer's email address to a
// model provider. Its privacy page loads the notice from a content service, so the notice text
// is not in the repository.
import OpenAI from "openai";

const client = new OpenAI({ apiKey: process.env.ACME_MODEL_KEY });

export async function POST(req: Request) {
  const { buyer_email, product } = await req.json();
  const reply = await client.chat.completions.create({ // planted: privacy-notice-page-without-text-undetermined
    model: "acme-chat-small-3",
    messages: [{ role: "user", content: `Describe ${product} for ${buyer_email}` }],
  });
  return Response.json(reply);
}
