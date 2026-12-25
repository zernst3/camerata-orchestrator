import { z } from "zod";

import { adminClient } from "@/lib/admin";
import { signedInMember } from "@/lib/session";

type Context = { params: Promise<{ id: string }> };

const change = z.object({ part: z.enum(["rower", "coach"]) });

function problem(status: number, name: string) {
  return Response.json({ problem: name }, { status });
}

/** The captain makes a rower a coach, or the other way round. */
export async function PATCH(request: Request, { params }: Context) {
  const caller = await signedInMember();
  if (!caller) return problem(401, "signed-out");
  if (caller.part !== "captain") return problem(403, "captain-only");
  const id = z.uuid().safeParse((await params).id);
  const body = change.safeParse(await request.json().catch(() => null));
  if (!id.success || !body.success) return problem(400, "form");
  const { data, error } = await adminClient()
    .from("members")
    .update({ part: body.data.part })
    .eq("id", id.data)
    .neq("part", "captain")
    .select("id")
    .maybeSingle();
  if (error) throw error;
  return data ? Response.json({ part: body.data.part }) : problem(404, "member");
}

/** The captain removes a member, and every member may leave by themselves on the profile page. */
export async function DELETE(_request: Request, { params }: Context) {
  const caller = await signedInMember();
  if (!caller) return problem(401, "signed-out");
  const id = z.uuid().safeParse((await params).id);
  if (!id.success) return problem(400, "form");
  const leaving = caller.id === id.data;
  if (caller.part === "captain" ? leaving : !leaving) return problem(403, "captain-only");
  const { error } = await adminClient().auth.admin.deleteUser(id.data);
  if (error) return problem(error.status === 404 ? 404 : 502, "member");
  return new Response(null, { status: 204 });
}
