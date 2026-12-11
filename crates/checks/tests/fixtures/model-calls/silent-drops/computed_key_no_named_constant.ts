import OpenAI from "openai";

const CONFIG = { [key]: "acme-x" };

new OpenAI().chat.completions.create({ model: CONFIG.model, messages: [] });
