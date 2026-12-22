// app/api/chat/route.ts
const limit = new Ratelimit({ redis: Redis.fromEnv(), limiter: Ratelimit.slidingWindow(30, "1 h") });

export async function POST(req: Request) {
  const session = await auth();
  if (!session) return new Response("Sign in", { status: 401 });
  const { success } = await limit.limit(session.user.id);
  if (!success) return new Response("Limit reached", { status: 429 });
  const { messages } = ChatBody.parse(await req.json());
  const result = streamText({
    model: openai(env.CHAT_MODEL),
    maxOutputTokens: 800,
    messages: await convertToModelMessages(messages),
  });
  return result.toUIMessageStreamResponse();
}
