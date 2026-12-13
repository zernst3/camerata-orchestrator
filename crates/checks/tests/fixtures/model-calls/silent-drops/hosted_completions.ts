import AnthropicAws from "@anthropic-ai/aws-sdk";
import { AnthropicFoundry } from "@anthropic-ai/foundry-sdk";
import { AnthropicGoogleCloud } from "@anthropic-ai/google-cloud-sdk";

const aws = new AnthropicAws();
const foundry = new AnthropicFoundry();
const googleCloud = new AnthropicGoogleCloud();

export const viaAws = () =>
  aws.completions.create({ model: "acme-legacy-aws", prompt: "Hi", max_tokens_to_sample: 5 });
export const viaFoundry = () =>
  foundry.completions.create({ model: "acme-legacy-foundry", prompt: "Hi", max_tokens_to_sample: 5 });
export const viaGoogleCloud = () =>
  googleCloud.completions.create({ model: "acme-legacy-gcp", prompt: "Hi", max_tokens_to_sample: 5 });
