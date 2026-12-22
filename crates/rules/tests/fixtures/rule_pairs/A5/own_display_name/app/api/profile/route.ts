import { z } from "zod";
import { signedIn } from "@/lib/session";
import { supabaseAdmin } from "@/lib/supabase-admin";

const body = z.object({ displayName: z.string().trim().min(1).max(80) });

export async function PATCH(request: Request) {
  const { user } = await signedIn();
  if (!user) return Response.json({ error: { code: "SIGN_IN" } }, { status: 401 });
  const parsed = body.safeParse(await request.json().catch(() => null));
  if (!parsed.success) return Response.json({ error: { code: "INVALID_INPUT" } }, { status: 422 });
  const { error } = await supabaseAdmin.from("profiles").update({ display_name: parsed.data.displayName }).eq("user_id", user.id);
  if (error) return Response.json({ error: { code: "INTERNAL" } }, { status: 500 });
  return new Response(null, { status: 204 });
}
