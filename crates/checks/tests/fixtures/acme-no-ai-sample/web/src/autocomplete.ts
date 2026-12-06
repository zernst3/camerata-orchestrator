// Made-up product name autocomplete (acme-no-ai-sample, #458): a plain prefix search.
const NAMES = ["acme anvil", "acme rocket", "acme magnet"];

export const completions = {
  create({ prefix, limit }: { prefix: string; limit: number }) {
    return NAMES.filter((n) => n.startsWith(prefix)).slice(0, limit);
  },
};
