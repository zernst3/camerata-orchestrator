import { AnthropicNext } from "@anthropic-ai/sdk";

const client = new AnthropicNext();

export const reply = (request: object) => client.messages.create(request);
