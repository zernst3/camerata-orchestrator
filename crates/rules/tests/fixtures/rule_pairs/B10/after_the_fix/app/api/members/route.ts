import { z } from "zod";
import { logFailure } from "@/lib/log-failure";
import { addMember } from "@/lib/members";
import { ownerOfTeam, notAllowed } from "@/lib/session";

const newMember = z.object({ email: z.string().email().max(254) });

const UNIQUE_VIOLATION = "23505";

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
    if ((error as { code?: string }).code === UNIQUE_VIOLATION) {
      return Response.json(
        { error: { code: "ALREADY_MEMBER", message: "This person is already on the team." } },
        { status: 409 },
      );
    }
    const id = logFailure("could not add the member", error);
    return Response.json(
      { error: { code: "INTERNAL", message: "Please try again.", details: { id } } },
      { status: 500 },
    );
  }
}
