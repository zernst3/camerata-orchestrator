// lib/handbook.ts
const embedding = { model: "text-embedding-3-large", dimensions: 1536 };

export async function storePassages(articleId: string, passages: string[]) {
  const { data } = await openai.embeddings.create({ ...embedding, input: passages });
  await db.insert(sections).values(
    data.map((made, i) => ({ articleId, text: passages[i], embedding: made.embedding })),
  );
}

export async function answerFromHandbook(question: string) {
  const { data } = await openai.embeddings.create({ ...embedding, input: question });
  const hits = await db
    .select({ text: sections.text })
    .from(sections)
    .orderBy(cosineDistance(sections.embedding, data[0].embedding))
    .limit(6);
  return answerWith(question, hits);
}
