import { z } from "zod";
import { renameMember } from "@/lib/members";
import { currentMember, signInFirst } from "@/lib/session";

const change = z.object({ name: z.string().min(1).max(80) });

export async function PATCH(request: Request) {
  const me = await currentMember();
  if (!me) return signInFirst();
  await renameMember(me.id, change.parse(await request.json()));
  return new Response(null, { status: 204 });
}
