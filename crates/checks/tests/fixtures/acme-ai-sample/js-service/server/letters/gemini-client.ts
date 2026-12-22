// The Gemini client of the Acme letters: made up (acme-ai-sample, #382), used by refund-letter.ts.
import { GoogleGenAI } from "@google/genai";

export const letters = new GoogleGenAI({ apiKey: process.env.ACME_GEMINI_KEY });
