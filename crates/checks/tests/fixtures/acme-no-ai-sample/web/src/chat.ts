// Made-up chat between shoppers and staff (acme-no-ai-sample, #458). Nothing here calls a model;
// the words below only mention one.
// import OpenAI from "openai"; new OpenAI().chat.completions.create({ model: "acme-chat-1" })
import { completions } from "./autocomplete";

export const chat = {
  completions,
  note: "We do not use openai chat.completions.create({ model: 'acme' }) here.",
};

export function suggest(prefix: string) {
  return chat.completions.create({ prefix, limit: 5 });
}
