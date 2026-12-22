import OpenAI from "openai";

const CONFIG = { model: "acme-a", ["mod\u0065l"]: "acme-b" };
const PAIR = { model: "acme-a", "mod\u0065l": "acme-c" };

new OpenAI().chat.completions.create({ model: CONFIG.model, messages: [] });
new OpenAI().chat.completions.create({ model: PAIR.model, messages: [] });
new OpenAI().chat.completions.create({
  model: "acme-a",
  ["mod\u0065l"]: "acme-d",
  messages: [],
});
