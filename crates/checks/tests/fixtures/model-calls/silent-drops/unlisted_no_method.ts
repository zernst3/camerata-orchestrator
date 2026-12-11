import { OpenAIClient } from "@langchain/openai";

const c = new OpenAIClient();
c.chat.completions.create({ model: "acme-chat-1", messages: [] });
new OpenAIClient().chat.completions.create({ model: "acme-chat-2", messages: [] });
