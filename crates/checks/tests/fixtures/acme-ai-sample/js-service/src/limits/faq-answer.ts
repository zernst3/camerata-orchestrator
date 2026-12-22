// The Acme FAQ writer: a made-up helper (acme-ai-sample, #382) that answers one question.
import OpenAI from "openai";

const client = new OpenAI();

export async function answerFaq(question: string) {
  const reply = await client.chat.completions.create({ // planted: limits-no-cap
    model: "acme-chat-small-3",
    messages: [{ role: "user", content: question }],
  });
  return reply.choices[0].message.content;
}
