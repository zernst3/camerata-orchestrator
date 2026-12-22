// lib/support.ts
export async function answer(uploads: Upload[], question: string, user: User) {
  const documents = uploads.map((u) => u.text).join("\n");
  return anthropic.messages.create({
    model: env.SUPPORT_MODEL,
    max_tokens: 1000,
    system: `You are the support assistant of Acme. The customer is ${user.firstName}.`,
    messages: [{ role: "user", content: `<documents>${documents}</documents>\n${question}` }],
  });
}
