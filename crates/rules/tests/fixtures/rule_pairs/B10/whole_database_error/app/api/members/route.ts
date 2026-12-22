import { z } from "zod";
import { addMember } from "@/lib/members";
import { ownerOfTeam, notAllowed } from "@/lib/session";

const newMember = z.object({ email: z.string().email().max(254) });

export async function POST(request: Request) {
  const owner = await ownerOfTeam();
  if (!owner) return notAllowed();
  const input = newMember.safeParse(await request.json().catch(() => null));
  if (!input.success) {
    return Response.json(
      { error: { code: "INVALID_EMAIL", message: "Enter a valid email address." } },
      { status: 400 },
    );
  }
  try {
    return Response.json(await addMember(owner.teamId, input.data.email), { status: 201 });
  } catch (error) {
    console.error(error);
    return Response.json(
      { error: { code: "INTERNAL", message: "Please try again." } },
      { status: 500 },
    );
  }
}
