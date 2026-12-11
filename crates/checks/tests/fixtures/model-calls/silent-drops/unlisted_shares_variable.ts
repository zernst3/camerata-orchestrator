import OpenAI from "openai";
import { AnthropicNext } from "@anthropic-ai/sdk";

export function reply(kind: string) {
  let client = new OpenAI();
  if (kind === "next") client = new AnthropicNext();
  return client.messages.create({ model: "acme-sonnet-1", max_tokens: 5, messages: [] });
}

export function chat(kind: string) {
  let client = new OpenAI();
  if (kind === "next") client = new AnthropicNext();
  return client.chat.completions.create({ model: "acme-chat-1", messages: [] });
}
