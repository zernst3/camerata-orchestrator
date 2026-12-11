import OpenAI from "openai";

const model = "acme-b";
const CONFIG = { model: "acme-a", model };

new OpenAI().chat.completions.create({ model: CONFIG.model, messages: [] });
