import OpenAI from "openai";
import { AnthropicNext } from "@anthropic-ai/sdk";

export function reply(kind: string) {
  const client = kind ? new OpenAI() : new AnthropicNext();
  return client.messages.create({ model: "acme-sonnet-1", max_tokens: 5, messages: [] });
}

export function future(kind: string) {
  const client = kind ? new OpenAI() : new AnthropicNext();
  return client.acmeFuture.generate({ model: "acme-sonnet-2" });
}
