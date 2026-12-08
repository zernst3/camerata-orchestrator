// Made-up title writer of the Acme help desk (acme-ai-sample, #458): the model id comes from an
// environment variable with a default in the code.
import { generateText } from "ai";
import { openai } from "@ai-sdk/openai";

export async function title(ticket) {
  const { text } = await generateText({ // planted: env-default-model-id
    model: openai(process.env.ACME_TITLE_MODEL ?? "acme-chat-small-3"),
    prompt: `Write a short title for: ${ticket}`,
  });
  return text;
}
