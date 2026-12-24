// lib/schema.ts
export const documents = pgTable("documents", {
  id: uuid("id").primaryKey(),
  teamId: uuid("team_id").notNull(),
  title: text("title").notNull(),
});

// lib/documents.ts
export async function addDocument(doc: NewDocument, chunks: Chunk[]) {
  await db.insert(documents).values(doc);
  await index.namespace(doc.teamId).upsert(
    chunks.map((c, i) => ({ id: `${doc.id}#${i}`, values: c.vector, metadata: { text: c.text } })),
  );
}

export async function deleteDocument(id: string, session: Session) {
  await db
    .delete(documents)
    .where(and(eq(documents.id, id), eq(documents.teamId, session.teamId)));
}
