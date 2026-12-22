import OpenAI from "openai";

export function coalesce(opts) {
  const client = opts.client ?? new OpenAI();
  return client.chat.completions.create({ model: "acme-fallback-coalesce", messages: [] });
}

export function either(opts) {
  const client = opts.client || new OpenAI();
  return client.chat.completions.create({ model: "acme-fallback-or", messages: [] });
}

export function guard(opts) {
  const client = opts.client && new OpenAI();
  return client.chat.completions.create({ model: "acme-fallback-and", messages: [] });
}
