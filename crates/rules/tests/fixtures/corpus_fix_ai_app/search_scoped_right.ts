// app/api/ask/route.ts
export async function findPassages(req: Request, vector: number[]) {
  const { orgId } = await requireSession(req);
  const hits = await index.namespace(orgId).query({ vector, topK: 8, includeMetadata: true });
  return hits.matches.map((m) => m.metadata?.text);
}
