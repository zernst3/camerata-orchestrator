import {
  embed,
  experimental_generateImage,
  experimental_generateSpeech,
  experimental_streamSpeech,
  experimental_streamTranscribe,
  experimental_transcribe,
  generateImage,
  generateSpeech,
  streamTranscription,
  transcribe,
} from "ai";
import { openai } from "@ai-sdk/openai";

export async function media(audio: Uint8Array) {
  await generateImage({ model: openai.image("acme-image"), prompt: "a lighthouse" });
  await experimental_generateImage({ model: openai.image("acme-image-old"), prompt: "x" });
  await generateSpeech({ model: openai.speech("acme-speech"), text: "Hello" });
  await experimental_generateSpeech({ model: openai.speech("acme-speech-old"), text: "Hello" });
  await experimental_streamSpeech({ model: openai.speech("acme-speech-stream"), text: "Hello" });
  await transcribe({ model: openai.transcription("acme-transcription"), audio });
  await experimental_transcribe({ model: openai.transcription("acme-transcription-old"), audio });
  await streamTranscription({ model: openai.transcription("acme-transcription-stream"), audio });
  await experimental_streamTranscribe({ model: openai.transcription("acme-transcription-stream-old"), audio });
  await embed({ model: openai.embedding("acme-embedding"), value: "Hello" });
}
