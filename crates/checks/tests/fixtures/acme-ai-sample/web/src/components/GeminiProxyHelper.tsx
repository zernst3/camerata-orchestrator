"use client";
// The Acme help assistant, done safely: a made-up client component (acme-ai-sample, #810). The
// Gemini client holds no key and sends its requests to the app's own endpoint, which holds it.
import { GoogleGenAI } from "@google/genai";

const ai = new GoogleGenAI({ httpOptions: { baseUrl: "/api/assist" } }); // planted: browser-gemini-client-no-key-twin

export async function askAcmeHelper(question: string) {
  const reply = await ai.models.generateContent({ model: "acme-flash-1", contents: question });
  return reply.text;
}
