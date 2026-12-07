"use client";
// The Acme help chat box: a made-up client component (acme-ai-sample, #371). It builds the model
// client in the browser, so the key ships to every visitor.
import OpenAI from "openai";

const acmeKey = "acme-demo-key";
const client = new OpenAI({ apiKey: acmeKey, dangerouslyAllowBrowser: true }); // planted: browser-sdk-switch

export async function askAcme(question: string) {
  const reply = await client.chat.completions.create({
    model: "gpt-4o-mini-2024-07-18",
    messages: [{ role: "user", content: question }],
  });
  return reply.choices[0].message.content;
}
