// lib/mail-assistant.ts
export async function handleIncoming(email: IncomingEmail, owner: Owner) {
  await generateText({
    model,
    maxOutputTokens: 1000,
    stopWhen: isStepCount(8),
    system: "You handle incoming email for the owner of the mailbox.",
    prompt: `<email>${email.body}</email>`,
    tools: { searchMailbox: searchMailbox(owner), createDraft: createDraft(owner) },
  });
}

export const createDraft = (owner: Owner) =>
  tool({
    description: "Save a draft in the owner's own mailbox.",
    inputSchema: z.object({ to: z.string().email(), subject: z.string(), body: z.string() }),
    execute: (draft) => db.insert(drafts).values({ ownerId: owner.id, ...draft }),
  });
