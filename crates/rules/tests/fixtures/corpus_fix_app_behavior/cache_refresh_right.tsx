// app/projects/actions.ts
"use server";
export async function addProject(form: FormData) {
  const session = await requireSession();
  const { name } = NewProject.parse(Object.fromEntries(form));
  await db.project.create({ data: { name, teamId: session.teamId } });
  redirect("/projects");
}

// app/projects/page.tsx
export default async function Projects() {
  const session = await requireSession();
  const projects = await db.project.findMany({ where: { teamId: session.teamId }, take: 50 });
  return (
    <form action={addProject}>
      <input name="name" required />
      <SubmitButton>Add</SubmitButton>
      <ul>{projects.map((p) => <li key={p.id}>{p.name}</li>)}</ul>
    </form>
  );
}
