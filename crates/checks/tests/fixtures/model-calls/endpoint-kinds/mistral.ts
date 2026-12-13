import { Mistral } from "@mistralai/mistralai";

const mistral = new Mistral({ apiKey: process.env.MISTRAL_API_KEY ?? "" });

export async function media(file: Blob) {
  await mistral.audio.speech.complete({ model: "acme-speech", input: "Hello" });
  await mistral.audio.transcriptions.complete({ model: "acme-transcription", file });
  await mistral.audio.transcriptions.stream({ model: "acme-transcription-stream", file });
  await mistral.classifiers.moderate({ model: "acme-moderation", inputs: ["Hello"] });
  await mistral.classifiers.moderateChat({ model: "acme-moderation-chat", inputs: [] });
  await mistral.embeddings.create({ model: "acme-embedding", inputs: ["Hello"] });
}
