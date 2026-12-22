import { generateText } from "ai";
import { createAnthropic } from "@ai-sdk/anthropic";
import { createOpenAI } from "@ai-sdk/openai";

export const twoFactories = (useClaude: boolean) => {
  const provider = useClaude ? createAnthropic({}) : createOpenAI({});
  return generateText({ model: provider("acme-two-factories"), prompt: "hi" });
};

export const nonFactory = (useClaude: boolean, fallback: any) => {
  const provider = useClaude ? createAnthropic({}) : fallback;
  return generateText({ model: provider("acme-non-factory"), prompt: "hi" });
};
