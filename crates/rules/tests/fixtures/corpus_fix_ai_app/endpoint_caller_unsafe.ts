// app/api/chat/route.ts
export async function POST(req: Request) {
  const { messages } = ChatBody.parse(await req.json());
  const result = streamText({
    model: openai(env.CHAT_MODEL),
    maxOutputTokens: 800,
    messages: await convertToModelMessages(messages),
  });
  return result.toUIMessageStreamResponse();
}
