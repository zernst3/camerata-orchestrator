import { z } from "zod";
import { supabaseAdmin } from "@/lib/supabase-admin";
import { signedIn } from "@/lib/session";

const params = z.object({ id: z.string().uuid() });

export async function DELETE(_request: Request, context: { params: Promise<{ id: string }> }) {
  const { user } = await signedIn();
  if (!user) return Response.json({ error: { code: "SIGN_IN" } }, { status: 401 });
  const parsed = params.safeParse(await context.params);
  if (!parsed.success) return Response.json({ error: { code: "NOT_FOUND" } }, { status: 404 });
  const { error } = await supabaseAdmin.from("projects").delete().eq("id", parsed.data.id);
  if (error) return Response.json({ error: { code: "INTERNAL" } }, { status: 500 });
  return new Response(null, { status: 204 });
}
