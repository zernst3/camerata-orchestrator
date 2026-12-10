import OpenAI from "openai";
import Anthropic from "@anthropic-ai/sdk";

let client = new OpenAI();

export function setup() {
  client = new Anthropic();
  function helper() {
    let client = 1;
    return client;
  }
  return helper();
}

export const reply = () =>
  client.messages.create({ model: "acme-sonnet-1", max_tokens: 5, messages: [] });
