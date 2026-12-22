import { z } from "zod";
import { supabaseAdmin } from "@/lib/supabase-admin";
import { signedIn } from "@/lib/session";

const query = z.object({ path: z.string().min(1).max(300) });

export async function GET(request: Request) {
  const { user } = await signedIn();
  if (!user) return Response.json({ error: { code: "SIGN_IN" } }, { status: 401 });
  const parsed = query.safeParse({ path: new URL(request.url).searchParams.get("path") });
  if (!parsed.success) return Response.json({ error: { code: "NOT_FOUND" } }, { status: 404 });
  const { data, error } = await supabaseAdmin.storage.from("files").createSignedUrl(parsed.data.path, 60);
  if (error) return Response.json({ error: { code: "NOT_FOUND" } }, { status: 404 });
  return Response.json({ url: data.signedUrl });
}
