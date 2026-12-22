// The Gemini client of the Acme letters with a time limit for every request: made up
// (acme-ai-sample, #382), used by refund-letter-timed.ts.
import { GoogleGenAI } from "@google/genai";

const TIME_LIMIT_MS = 20_000;

export const letters = new GoogleGenAI({
  apiKey: process.env.ACME_GEMINI_KEY,
  httpOptions: { timeout: TIME_LIMIT_MS },
});
