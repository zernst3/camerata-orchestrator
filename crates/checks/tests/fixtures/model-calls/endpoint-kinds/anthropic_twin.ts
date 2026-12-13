import Anthropic from "@anthropic-ai/sdk";

// The Anthropic SDK has no image, audio, embedding or moderation endpoint.
const client = new Anthropic();

export async function none() {
  await client.images.generate({ model: "acme-image", prompt: "x" });
  await client.audio.speech.create({ model: "acme-speech", input: "x" });
  await client.embeddings.create({ model: "acme-embedding", input: "x" });
  await client.moderations.create({ model: "acme-moderation", input: "x" });
}
