import OpenAI from "openai";
import { Gallery } from "@acme/gallery";

const client = new OpenAI();
const gallery = new Gallery();

// Voice management and provenance checks call no model.
export async function manage(consent: string) {
  await client.audio.voices.create({ name: "acme-voice" });
  await client.audio.voiceConsents.retrieve(consent);
  await client.contentProvenanceChecks.create({ url: "https://example.com/a.png" });
  // An unrelated library's method of the same path is not a model call.
  await gallery.images.generate({ model: "acme-not-a-model", prompt: "x" });
}
