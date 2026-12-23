import { NextResponse } from "next/server";
import { z } from "zod";
import { getUser } from "@/lib/auth";
import { supabaseAdmin } from "@/lib/supabase/admin";

const ProfileSchema = z.object({ displayName: z.string().trim().min(1).max(80) });

export async function PATCH(request: Request) {
  const user = await getUser();
  if (!user) {
    return NextResponse.json({ error: "Not signed in" }, { status: 401 });
  }

  const parsed = ProfileSchema.safeParse(await request.json());
  if (!parsed.success) {
    return NextResponse.json({ error: "Please enter a name" }, { status: 400 });
  }

  await supabaseAdmin
    .from("profiles")
    .update({ display_name: parsed.data.displayName })
    .eq("id", user.id);

  return NextResponse.json({ displayName: parsed.data.displayName });
}
