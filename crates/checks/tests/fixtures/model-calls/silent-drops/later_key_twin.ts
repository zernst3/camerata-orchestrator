import OpenAI from "openai";

const CONFIG = { [key]: "acme-x", ["temperature"]: 1, model: "acme-a", max: 3 };

new OpenAI().chat.completions.create({ model: CONFIG.model, messages: [] });
new OpenAI().chat.completions.create({ [key]: 1, ["temperature"]: 1, model: "acme-b", messages: [] });
