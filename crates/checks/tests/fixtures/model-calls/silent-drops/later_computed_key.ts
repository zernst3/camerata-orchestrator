import OpenAI from "openai";

const CONFIG = { model: "acme-a", [key]: "acme-b" };
const REQUEST = { model: "acme-a", [key]: "acme-c", messages: [] };

new OpenAI().chat.completions.create({ model: CONFIG.model, messages: [] });
new OpenAI().chat.completions.create(REQUEST);
new OpenAI().chat.completions.create({ model: "acme-a", [key]: "acme-d", messages: [] });
