// Made-up reply helper of the Acme help desk (acme-ai-sample, #458): the model id is a literal at
// the call.
import OpenAI from "openai";

const client = new OpenAI();

export async function reply(question) {
  await client.models.list(); // planted: no-entry-twin-of-literal-model-id
  return client.chat.completions.create({ // planted: literal-model-id
    model: "acme-chat-large-2",
    messages: [{ role: "user", content: question }],
  });
}
