// Made-up reply helper of the Acme billing desk (acme-ai-sample, #460): a model call that gives
// the model no tools, the twin of the support agent.
import OpenAI from "openai";

const client = new OpenAI();

export async function plainReply(question) {
  return client.chat.completions.create({ // planted: tools-none-twin
    model: "acme-chat-small-1",
    messages: [{ role: "user", content: question }],
  });
}
