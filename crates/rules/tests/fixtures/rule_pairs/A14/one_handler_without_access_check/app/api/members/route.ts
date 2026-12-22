import { listMembersFor } from "@/lib/members";
import { signedInUser, signInFirst } from "@/lib/session";

export async function GET() {
  const user = await signedInUser();
  if (!user) return signInFirst();
  return Response.json(await listMembersFor(user.id, { limit: 50 }));
}
