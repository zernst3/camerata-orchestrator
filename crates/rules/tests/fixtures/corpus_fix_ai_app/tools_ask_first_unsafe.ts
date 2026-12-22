// lib/tools.ts
export const projectTools = (session: Session) => ({
  deleteProject: tool({
    description: "Delete a project. Ask the user first and set confirmed to true.",
    inputSchema: z.object({ id: z.string().uuid(), confirmed: z.boolean() }),
    execute: async ({ id, confirmed }) => {
      if (!confirmed) return "Ask the user first.";
      await db
        .delete(projects)
        .where(and(eq(projects.id, id), eq(projects.teamId, session.teamId)));
      return "Deleted.";
    },
  }),
});
