// A made-up shared helper (acme-ai-sample, #810). No directive, a path that decides nothing and
// no importer: where it runs is not determined, so its keyed Gemini client is not assessed.
const { GoogleGenerativeAI } = require("@google/generative-ai");

export const acmeGemini = new GoogleGenerativeAI("acme-demo-key"); // planted: browser-gemini-client-undetermined
