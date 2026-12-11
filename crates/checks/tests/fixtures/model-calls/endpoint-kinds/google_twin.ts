import { GoogleGenAI } from "@google/genai";

const ai = new GoogleGenAI({});

// Model metadata and token counts call no model endpoint that answers.
export async function look() {
  await ai.models.get({ model: "acme-image-generate" });
  await ai.models.list();
}
