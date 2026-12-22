import { z } from "zod";
import { signedIn } from "@/lib/session";

const newTeam = z.object({ name: z.string().trim().min(1).max(80) });

export async function POST(request: Request) {
  const { supabase, user } = await signedIn();
  if (!user) return Response.json({ error: { code: "SIGN_IN" } }, { status: 401 });
  const input = newTeam.safeParse(await request.json().catch(() => null));
  if (!input.success) return Response.json({ error: { code: "INVALID_NAME" } }, { status: 400 });
  const { error } = await supabase.from("teams").insert({ owner_id: user.id, name: input.data.name });
  if (error) return Response.json({ error: { code: "INTERNAL" } }, { status: 500 });
  return new Response(null, { status: 201 });
}
