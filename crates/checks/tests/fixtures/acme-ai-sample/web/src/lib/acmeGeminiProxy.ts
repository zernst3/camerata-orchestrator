// A made-up shared helper (acme-ai-sample, #810), the twin of acmeGemini.ts: where it runs is
// not determined either, but its Gemini client holds no key, so there is nothing to assess.
import * as genai from "@google/genai";

export const acmeGeminiProxy = new genai.GoogleGenAI({ httpOptions: { baseUrl: "/api/assist" } }); // planted: browser-gemini-client-undetermined-twin
