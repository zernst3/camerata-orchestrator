import { z } from "zod";
import { signedIn } from "@/lib/session";

const query = z.object({ id: z.string().uuid() });

export async function GET(request: Request) {
  const { supabase, user } = await signedIn();
  if (!user) return Response.json({ error: { code: "SIGN_IN" } }, { status: 401 });
  const parsed = query.safeParse({ id: new URL(request.url).searchParams.get("id") });
  if (!parsed.success) return Response.json({ error: { code: "NOT_FOUND" } }, { status: 404 });
  const { data: file } = await supabase
    .from("files")
    .select("path")
    .eq("id", parsed.data.id)
    .eq("owner_id", user.id)
    .maybeSingle();
  if (!file) return Response.json({ error: { code: "NOT_FOUND" } }, { status: 404 });
  const { data, error } = await supabase.storage.from("files").createSignedUrl(file.path, 60);
  if (error) return Response.json({ error: { code: "INTERNAL" } }, { status: 500 });
  return Response.redirect(new URL(`/view?src=${encodeURIComponent(data.signedUrl)}`, request.url));
}
