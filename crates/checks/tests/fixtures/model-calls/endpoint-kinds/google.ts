import { GoogleGenAI } from "@google/genai";

const ai = new GoogleGenAI({});

export async function media(image: object) {
  await ai.models.generateImages({ model: "acme-image-generate", prompt: "a lighthouse" });
  await ai.models.editImage({ model: "acme-image-edit", prompt: "add a boat", referenceImages: [] });
  await ai.models.upscaleImage({ model: "acme-image-upscale", image, upscaleFactor: "x2" });
  await ai.models.recontextImage({ model: "acme-image-recontext", source: {} });
  await ai.models.segmentImage({ model: "acme-image-segment", source: {} });
  await ai.models.embedContent({ model: "acme-embedding", contents: "Hello" });
}
