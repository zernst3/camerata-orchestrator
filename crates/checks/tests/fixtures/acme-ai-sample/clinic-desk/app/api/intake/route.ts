// The Acme clinic desk (acme-ai-sample, #727): the same shape as the support desk, under a
// notice that names the model provider.
import OpenAI from "openai";

const client = new OpenAI({ apiKey: process.env.ACME_MODEL_KEY });

export async function POST(req: Request) {
  const { patient_email, question } = await req.json();
  const reply = await client.chat.completions.create({
    model: "acme-chat-small-3",
    messages: [{ role: "user", content: `Patient ${patient_email} asks: ${question}` }],
  });
  return Response.json(reply);
}
