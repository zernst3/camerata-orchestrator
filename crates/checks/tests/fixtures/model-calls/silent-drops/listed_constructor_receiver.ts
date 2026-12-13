import { ChatOpenAI } from "@langchain/openai";

const llm = new ChatOpenAI({ model: "acme-a" });
llm.chat.completions.create({ model: "acme-b", messages: [] });
