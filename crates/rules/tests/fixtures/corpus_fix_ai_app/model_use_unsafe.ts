// lib/research.ts
export async function research(question: string) {
  const messages: ModelMessage[] = [{ role: "user", content: question }];
  while (true) {
    const step = await generateText({
      model,
      tools: { searchOrders, readPage },
      maxOutputTokens: 1500,
      timeout: 60_000,
      messages,
    });
    messages.push(...step.response.messages);
    if (step.toolCalls.length === 0) return step.text;
  }
}
