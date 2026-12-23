// lib/research.ts
const agent = new ToolLoopAgent({
  model,
  tools: { searchOrders, readPage },
  maxOutputTokens: 1500,
  timeout: 60_000,
});

export async function research(question: string) {
  const { text } = await agent.generate({ prompt: question });
  return text;
}
