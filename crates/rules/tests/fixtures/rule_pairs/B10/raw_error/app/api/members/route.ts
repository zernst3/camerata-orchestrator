import { z } from "zod";
import { log } from "@/lib/log";
import { addMember } from "@/lib/members";
import { ownerOfTeam, notAllowed } from "@/lib/session";

const newMember = z.object({ email: z.string().email().max(254) });

export async function POST(request: Request) {
  const owner = await ownerOfTeam();
  if (!owner) return notAllowed();
  const input = newMember.parse(await request.json());
  try {
    return Response.json(await addMember(owner.teamId, input.email), { status: 201 });
  } catch (error) {
    log.error({ code: (error as { code?: string }).code }, "could not add the member");
    return Response.json(
      { error: { code: "INTERNAL", message: (error as Error).message } },
      { status: 500 },
    );
  }
}
