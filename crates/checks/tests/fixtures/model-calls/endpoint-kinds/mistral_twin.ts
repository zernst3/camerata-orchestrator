import { Mistral } from "@mistralai/mistralai";

const mistral = new Mistral({});

// Voice management calls no model.
export async function voices() {
  await mistral.audio.voices.create({ name: "acme-voice" });
  await mistral.audio.voices.search({});
}
