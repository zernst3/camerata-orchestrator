import OpenAI from "openai";

export function reply(opts) {
  const client = opts.client ?? new OpenAI();
  return client.chat.completions.create({ model: "acme-coalesce-1", messages: [] });
}
