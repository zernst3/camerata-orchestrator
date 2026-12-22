import { z } from "zod";
import { pool } from "@/lib/pool";
import { signedIn } from "@/lib/session";

const params = z.object({ id: z.string().uuid() });

export async function DELETE(_request: Request, context: { params: Promise<{ id: string }> }) {
  const user = await signedIn();
  if (!user) return Response.json({ error: { code: "SIGN_IN" } }, { status: 401 });
  const parsed = params.safeParse(await context.params);
  if (!parsed.success) return Response.json({ error: { code: "NOT_FOUND" } }, { status: 404 });
  const { rowCount } = await pool.query("delete from drafts where id = $1 and owner_id = $2", [
    parsed.data.id,
    user.id,
  ]);
  if (!rowCount) return Response.json({ error: { code: "NOT_FOUND" } }, { status: 404 });
  return new Response(null, { status: 204 });
}
