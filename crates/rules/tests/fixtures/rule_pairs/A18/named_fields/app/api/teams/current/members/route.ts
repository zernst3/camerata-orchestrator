import { listMembers } from "@/lib/members";
import { currentMember, signInFirst } from "@/lib/session";

export async function GET() {
  const me = await currentMember();
  if (!me) return signInFirst();
  return Response.json(await listMembers(me.team_id));
}
