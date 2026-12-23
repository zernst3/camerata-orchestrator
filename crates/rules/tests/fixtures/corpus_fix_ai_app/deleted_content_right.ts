// lib/schema.ts
export const documents = pgTable("documents", {
  id: uuid("id").primaryKey(),
  teamId: uuid("team_id").notNull(),
  title: text("title").notNull(),
});

export const sections = pgTable("sections", {
  id: uuid("id").primaryKey().defaultRandom(),
  documentId: uuid("document_id").notNull().references(() => documents.id, { onDelete: "cascade" }),
  content: text("content").notNull(),
  embedding: vector("embedding", { dimensions: 1536 }),
});

// lib/documents.ts
export async function addDocument(doc: NewDocument, chunks: Chunk[]) {
  await db.transaction(async (tx) => {
    await tx.insert(documents).values(doc);
    await tx.insert(sections).values(
      chunks.map((c) => ({ documentId: doc.id, content: c.text, embedding: c.vector })),
    );
  });
}

export async function deleteDocument(id: string, session: Session) {
  await db
    .delete(documents)
    .where(and(eq(documents.id, id), eq(documents.teamId, session.teamId)));
}
