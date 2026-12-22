// The Acme support reply route: a made-up Express handler (acme-ai-sample, #459). The prompt is
// written inline and the customer's question from the request is placed into it.
import express from "express";
import OpenAI from "openai";

const app = express();
const client = new OpenAI();

app.post("/support/reply", async (req, res) => {
  const reply = await client.chat.completions.create({
    model: "acme-chat-small-3",
    messages: [
      { role: "user", content: `Reply kindly to this Acme customer: ${req.body.question}` }, // planted: prompt-inline-with-input
    ],
  });
  res.json(reply);
});

export async function listModels() {
  return client.models.list(); // planted: no-entry-twin-of-prompt-inline-with-input
}
