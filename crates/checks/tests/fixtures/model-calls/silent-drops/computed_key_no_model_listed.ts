import OpenAI from "openai";

const client = new OpenAI();

export function check(input, k, v) {
  return client.moderations.create({ input, [k]: v });
}
