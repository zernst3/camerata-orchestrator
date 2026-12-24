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
      <p>We share your data only with Stripe for payments and with our hosting company.</p>
    </main>
  );
}
