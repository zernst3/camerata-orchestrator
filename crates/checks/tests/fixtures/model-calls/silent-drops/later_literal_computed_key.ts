import OpenAI from "openai";

const CONFIG = { model: "acme-a", ["model"]: "acme-b" };
const REQUEST = { model: "acme-a", ["model"]: "acme-c", messages: [] };

new OpenAI().chat.completions.create({ model: CONFIG.model, messages: [] });
new OpenAI().chat.completions.create(REQUEST);
new OpenAI().chat.completions.create({ model: "acme-a", ["model"]: "acme-d", messages: [] });
