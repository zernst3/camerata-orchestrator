// The Acme refund letter, bounded: a made-up helper (acme-ai-sample, #382). The time limit is on
// the shared client.
import { letters } from "./gemini-client-timed";

export async function refundLetterTimed(name: string) {
  return letters.models.generateContent({ // planted: limits-shared-client-no-time-limit-twin
    model: "acme-flash-1",
    contents: `Write a refund letter to ${name}`,
    config: { maxOutputTokens: 600 },
  });
}
