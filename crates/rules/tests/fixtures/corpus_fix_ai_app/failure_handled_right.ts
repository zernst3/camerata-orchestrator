// lib/report.ts
export async function writeReport(teamId: string, input: string) {
  const answer = await openai.responses.create({
    model: env.REPORT_MODEL,
    max_output_tokens: 800,
    input,
  });
  await db.insert(reports).values({
    teamId,
    body: answer.output_text,
    status: answer.status === "completed" ? "done" : "unfinished",
  });
}
