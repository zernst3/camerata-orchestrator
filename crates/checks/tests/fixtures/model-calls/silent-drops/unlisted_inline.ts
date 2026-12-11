import { AnthropicNext } from "@anthropic-ai/sdk";

export const reply = (model: string) =>
  new AnthropicNext().messages.create({ model, max_tokens: 5, messages: [] });
