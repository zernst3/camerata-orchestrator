// The Acme refund letter: a made-up helper (acme-ai-sample, #382). The client is made in another
// file, and nothing in either file ends a request the provider never answers.
import { letters } from "./gemini-client";

export async function refundLetter(name: string) {
  return letters.models.generateContent({ // planted: limits-shared-client-no-time-limit
    model: "acme-flash-1",
    contents: `Write a refund letter to ${name}`,
    config: { maxOutputTokens: 600 },
  });
}
