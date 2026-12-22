// The Acme FAQ writer after the fix (acme-ai-sample, #382): a made-up helper with room in the limit
// for a model that thinks first, and an answer that was cut off is a failure.
import OpenAI from "openai";

const client = new OpenAI({ timeout: 45_000, maxRetries: 1 });

export async function answerFaqChecked(question: string) {
  const reply = await client.chat.completions.create({ // planted: limits-cut-answer-is-a-failure
    model: "acme-chat-small-3",
    messages: [{ role: "user", content: question }],
    max_completion_tokens: 4000,
  });
  const choice = reply.choices[0];
  if (choice.finish_reason === "length") throw new Error("The answer is incomplete. Try again.");
  return choice.message.content;
}
