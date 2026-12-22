// The Acme catalog texts: made up (acme-ai-sample, #382). Several small calls in one file, each
// with its limits set in its own way.
import OpenAI from "openai";
import { generateText } from "ai";
import { openai } from "@ai-sdk/openai";

const client = new OpenAI({ timeout: 30_000 });
const SHORT = { max_tokens: 60, temperature: 0.2 };

export async function productTitle(product: string) {
  return client.chat.completions.create({ // planted: limits-one-call-of-many-twin
    model: "acme-chat-small-3",
    messages: [{ role: "user", content: `Name this product: ${product}` }],
    ...SHORT,
  });
}

export async function productSubtitle(product: string) {
  return client.chat.completions.create(
    {
      model: "acme-chat-small-3",
      messages: [{ role: "user", content: `One line on: ${product}` }],
      max_tokens: 40,
    },
    { timeout: 5_000 },
  );
}

export async function productKeywords(product: string) {
  return generateText({
    model: openai("acme-chat-small-3"),
    prompt: `Keywords for: ${product}`,
    maxOutputTokens: 80,
    abortSignal: AbortSignal.timeout(10_000),
  });
}

export async function productDescription(product: string, details: string) {
  const messages = [
    { role: "system" as const, content: "You write for the Acme catalog. Keep it factual." },
    { role: "user" as const, content: `${product}\n\n${details}` },
  ];
  return client.chat.completions.create({
    model: "acme-chat-small-3",
    messages,
    max_tokens: 500,
    temperature: 0.2,
  });
}

export async function productWarning(product: string) {
  return client.chat.completions.create({
    model: "acme-chat-small-3",
    messages: [{ role: "user", content: `Safety note for: ${product}` }],
    ...SHORT,
  });
}
