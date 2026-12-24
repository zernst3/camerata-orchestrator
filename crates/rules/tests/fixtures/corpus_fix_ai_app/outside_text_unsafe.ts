// lib/support.ts
export async function answer(uploads: Upload[], question: string, user: User) {
  const documents = uploads.map((u) => u.text).join("\n");
  return anthropic.messages.create({
    model: env.SUPPORT_MODEL,
    max_tokens: 1000,
    system: `You are the support assistant of Acme. Use these documents:\n${documents}`,
    messages: [{ role: "user", content: question }],
  });
}
