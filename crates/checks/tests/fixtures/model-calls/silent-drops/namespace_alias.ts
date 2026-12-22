import * as ns from "@anthropic-ai/aws-sdk";

const sdk = ns;

export const viaAlias = () => {
  const client = new sdk.AnthropicAws();
  return client.completions.create({ model: "acme-legacy-ns-alias", prompt: "Hi", max_tokens_to_sample: 5 });
};
