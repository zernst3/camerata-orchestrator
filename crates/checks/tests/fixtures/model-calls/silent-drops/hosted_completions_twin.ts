import { AnthropicBedrock } from "@anthropic-ai/bedrock-sdk";
import { AnthropicVertex } from "@anthropic-ai/vertex-sdk";

// Both extend BaseAnthropic, which has no `completions`: these calls name no model API.
const bedrock = new AnthropicBedrock();
const vertex = new AnthropicVertex();

export const viaBedrock = () =>
  bedrock.completions.create({ model: "acme-legacy-bedrock", prompt: "Hi", max_tokens_to_sample: 5 });
export const viaVertex = () =>
  vertex.completions.create({ model: "acme-legacy-vertex", prompt: "Hi", max_tokens_to_sample: 5 });
