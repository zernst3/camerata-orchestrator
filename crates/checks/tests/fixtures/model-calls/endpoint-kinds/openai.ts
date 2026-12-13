import OpenAI from "openai";

const client = new OpenAI();

export async function media(file: File) {
  await client.images.generate({ model: "acme-image-generate", prompt: "a lighthouse" });
  await client.images.edit({ model: "acme-image-edit", image: file, prompt: "add a boat" });
  await client.images.createVariation({ model: "acme-image-variation", image: file });
  await client.audio.speech.create({ model: "acme-speech", voice: "alloy", input: "Hello" });
  await client.audio.transcriptions.create({ model: "acme-transcription", file });
  await client.audio.translations.create({ model: "acme-translation", file });
  await client.embeddings.create({ model: "acme-embedding", input: "Hello" });
  await client.moderations.create({ model: "acme-moderation", input: "Hello" });
  // The model is optional on moderations: the library's default applies.
  await client.moderations.create({ input: "Hello" });
}
