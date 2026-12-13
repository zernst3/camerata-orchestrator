import OpenAI from "openai";
import Anthropic from "@anthropic-ai/sdk";

const client = new OpenAI();

export function withOwn(client) {
  client = new Anthropic();
  return client.messages.create({ model: "acme-sonnet-1", max_tokens: 5, messages: [] });
}

export const chat = () => client.chat.completions.create({ model: "acme-chat-1", messages: [] });
