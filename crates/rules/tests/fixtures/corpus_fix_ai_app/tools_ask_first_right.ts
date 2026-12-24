// lib/tools.ts
export const projectTools = (session: Session) => ({
  deleteProject: tool({
    description: "Move a project to the trash.",
    inputSchema: z.object({ id: z.string().uuid() }),
    execute: ({ id }) =>
      db
        .update(projects)
        .set({ deletedAt: new Date() })
        .where(and(eq(projects.id, id), eq(projects.teamId, session.teamId))),
  }),
});

// app/trash/actions.ts
export async function restoreProject(id: string) {
  const session = await requireSession();
  await db
    .update(projects)
    .set({ deletedAt: null })
    .where(and(eq(projects.id, id), eq(projects.teamId, session.teamId)));
}
