// lib/ask.ts
const Query = z.object({ report: z.enum(["sales", "refunds"]), from: z.string().date() });
const REPORTS = { sales, refunds };

export async function askReport(question: string, session: Session) {
  const { output } = await generateText({
    model,
    maxOutputTokens: 200,
    prompt: question,
    output: Output.object({ schema: Query }),
  });
  const table = REPORTS[output.report];
  return db
    .select()
    .from(table)
    .where(and(eq(table.teamId, session.teamId), gte(table.createdAt, new Date(output.from))))
    .limit(200);
}
