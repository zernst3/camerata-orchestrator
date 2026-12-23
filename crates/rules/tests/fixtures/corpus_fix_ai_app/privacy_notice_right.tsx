// lib/reply.ts
export async function draftReply(message: CustomerMessage) {
  const answer = await openai.responses.create({
    model: env.REPLY_MODEL,
    max_output_tokens: 600,
    input: message.body,
  });
  return answer.output_text;
}

// app/privacy/page.tsx
export default function Privacy() {
  return (
    <main>
      <h1>Privacy</h1>
      <p>Stripe handles payments, and our hosting company stores the data.</p>
      <p>Companies that provide our AI features process the messages you write to support.</p>
    </main>
  );
}
