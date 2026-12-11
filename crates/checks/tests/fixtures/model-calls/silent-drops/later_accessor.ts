import OpenAI from "openai";

const CONFIG = {
  model: "acme-a",
  get model() {
    return pick();
  },
};

new OpenAI().chat.completions.create({ model: CONFIG.model, messages: [] });
