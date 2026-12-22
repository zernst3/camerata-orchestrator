import AnthropicAws from "@anthropic-ai/aws-sdk";
import { AnthropicFoundry } from "@anthropic-ai/foundry-sdk";
import { AnthropicGoogleCloud } from "@anthropic-ai/google-cloud-sdk";

const Aws = AnthropicAws;
const Foundry = AnthropicFoundry;
const Gcp = AnthropicGoogleCloud;

export const viaAws = () => {
  const client = new Aws();
  return client.completions.create({ model: "acme-legacy-aws", prompt: "Hi", max_tokens_to_sample: 5 });
};

export const viaFoundry = () => {
  const client = new Foundry();
  return client.completions.create({ model: "acme-legacy-foundry", prompt: "Hi", max_tokens_to_sample: 5 });
};

export const viaGoogleCloud = () => {
  const client = new Gcp();
  return client.completions.create({ model: "acme-legacy-gcp", prompt: "Hi", max_tokens_to_sample: 5 });
};
