// The Acme gateway answer: made up (acme-ai-sample, #382). Every request goes to the company's own
// model gateway, which may set the limits, and nothing in this repository says whether it does.
import OpenAI from "openai";

const gateway = new OpenAI({ baseURL: process.env.ACME_MODEL_GATEWAY_URL });

export async function gatewayAnswer(question: string) {
  return gateway.chat.completions.create({ // planted: limits-set-by-a-gateway
    model: "acme-chat-small-3",
    messages: [{ role: "user", content: question }],
  });
}
