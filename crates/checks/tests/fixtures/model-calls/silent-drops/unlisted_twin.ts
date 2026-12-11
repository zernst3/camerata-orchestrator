import OpenAI from "openai";
import { Mailer } from "@acme/mail";

export function send(kind: string) {
  let client = new OpenAI();
  if (kind === "mail") client = new Mailer();
  return client.messages.create({ model: "acme-sonnet-1", max_tokens: 5, messages: [] });
}
