// lib/ask.ts
export async function askReport(question: string) {
  const { text: sql } = await generateText({
    model,
    maxOutputTokens: 200,
    prompt: `Write one Postgres query that answers this question: ${question}`,
  });
  if (/drop|delete/i.test(sql)) throw new Error("not allowed");
  const { rows } = await pool.query(sql);
  return rows;
}
