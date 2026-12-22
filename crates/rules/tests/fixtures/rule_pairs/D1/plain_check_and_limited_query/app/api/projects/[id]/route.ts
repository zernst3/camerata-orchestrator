import { z } from "zod";
import { pool } from "@/lib/pool";
import { signedIn } from "@/lib/session";

const params = z.object({ id: z.string().uuid() });

export async function DELETE(_request: Request, context: { params: Promise<{ id: string }> }) {
  const user = await signedIn();
  if (!user) return Response.json({ error: { code: "SIGN_IN" } }, { status: 401 });
  const parsed = params.safeParse(await context.params);
  if (!parsed.success) return Response.json({ error: { code: "NOT_FOUND" } }, { status: 404 });
  const { rows } = await pool.query("select id, owner_id from projects where id = $1", [
    parsed.data.id,
  ]);
  const project = rows[0];
  if (!project || project.owner_id !== user.id) return Response.json({ error: { code: "NOT_FOUND" } }, { status: 404 });
  await pool.query("delete from projects where id = $1", [project.id]);
  return new Response(null, { status: 204 });
}
