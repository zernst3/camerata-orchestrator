// The Acme FAQ writer, bounded: a made-up helper (acme-ai-sample, #382). The answer has a limit
// from the settings, and the library ends a request that takes too long.
import OpenAI from "openai";

const client = new OpenAI();

export async function answerFaqShort(question: string) {
  const reply = await client.chat.completions.create({ // planted: limits-no-cap-twin
    model: "acme-chat-small-3",
    messages: [{ role: "user", content: question }],
    max_completion_tokens: Number(process.env.ACME_FAQ_MAX_TOKENS ?? 400),
  });
  return reply.choices[0].message.content;
}
