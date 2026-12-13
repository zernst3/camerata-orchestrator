import { generateImage } from "./images";

function transcribe(audio: Uint8Array) {
  return audio.length;
}

// Functions of the same names that are not the AI SDK's.
export async function media(audio: Uint8Array) {
  await generateImage({ model: "acme-not-a-model", prompt: "a lighthouse" });
  return transcribe(audio);
}
