// lib/mail-assistant.ts
export async function handleIncoming(email: IncomingEmail, owner: Owner) {
  await generateText({
    model,
    maxOutputTokens: 1000,
    stopWhen: isStepCount(8),
    system: "You handle incoming email for the owner of the mailbox.",
    prompt: `<email>${email.body}</email>`,
    tools: { searchMailbox: searchMailbox(owner), sendEmail: sendEmail(owner) },
  });
}

export const sendEmail = (owner: Owner) =>
  tool({
    description: "Send an email from the owner's address.",
    inputSchema: z.object({ to: z.string().email(), subject: z.string(), body: z.string() }),
    execute: (mail) => mailer.send({ from: owner.email, ...mail }),
  });
