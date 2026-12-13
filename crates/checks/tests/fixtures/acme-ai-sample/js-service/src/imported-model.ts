// Made-up ticket triage of the Acme help desk (acme-ai-sample, #458): the model id is imported
// from another file, which the extractor does not follow.
import { GoogleGenAI } from "@google/genai";
import { TRIAGE_MODEL } from "./settings";

const ai = new GoogleGenAI({});

export async function triage(ticket: string) {
  await ai.models.list(); // planted: no-entry-twin-of-unresolved-model-id-import
  return ai.models.generateContent({ // planted: unresolved-model-id-import
    model: TRIAGE_MODEL,
    contents: `Which team owns this ticket? ${ticket}`,
  });
}
