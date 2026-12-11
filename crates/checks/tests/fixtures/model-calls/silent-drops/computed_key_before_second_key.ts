import { ChatOpenAI } from "@langchain/openai";

export function chat(extra) {
  return new ChatOpenAI({ [extra]: 1, modelName: "acme-a" });
}
