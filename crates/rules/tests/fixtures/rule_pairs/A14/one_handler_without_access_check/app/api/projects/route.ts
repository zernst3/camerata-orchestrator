import { listProjectsOf } from "@/lib/projects";
import { signedInUser, signInFirst } from "@/lib/session";

export async function GET() {
  const user = await signedInUser();
  if (!user) return signInFirst();
  return Response.json(await listProjectsOf(user.id, { limit: 50 }));
}
