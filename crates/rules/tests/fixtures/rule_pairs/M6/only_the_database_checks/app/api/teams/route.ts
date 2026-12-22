import { signedIn } from "@/lib/session";

export async function POST(request: Request) {
  const { supabase, user } = await signedIn();
  if (!user) return Response.json({ error: { code: "SIGN_IN" } }, { status: 401 });
  const body = await request.json();
  const { error } = await supabase.from("teams").insert({ owner_id: user.id, name: body.name });
  if (error) return Response.json({ error: { code: "INTERNAL" } }, { status: 500 });
  return new Response(null, { status: 201 });
}
