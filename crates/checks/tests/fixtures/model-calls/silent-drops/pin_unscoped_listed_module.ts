import { OpenAINext } from "openai";

const client = new OpenAINext();

export const chat = () => client.chat.completions.create({ model: "acme-chat-1", messages: [] });
