"use client";
// The Acme help assistant: a made-up client component (acme-ai-sample, #810). It builds the
// Gemini client in the browser with a key, so the key ships to every visitor.
import { GoogleGenAI } from "@google/genai";

const acmeGeminiKey = "acme-demo-key";
const ai = new GoogleGenAI({ apiKey: acmeGeminiKey }); // planted: browser-gemini-client

export async function askAcmeHelper(question: string) {
  const reply = await ai.models.generateContent({ model: "acme-flash-1", contents: question });
  return reply.text;
}
