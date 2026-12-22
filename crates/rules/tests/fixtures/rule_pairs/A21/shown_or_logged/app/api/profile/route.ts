import { z } from "zod";
import { log } from "@/lib/log";
import { updateProfile } from "@/lib/profiles";
import { signedInUser, signInFirst } from "@/lib/session";

const profile = z.object({ name: z.string().min(1).max(80) });

export async function PATCH(request: Request) {
  const user = await signedInUser();
  if (!user) return signInFirst();
  const input = profile.safeParse(await request.json());
  if (!input.success) {
    return Response.json(
      { error: { code: "INVALID_PROFILE", message: "Check the name." } },
      { status: 400 },
    );
  }
  try {
    await updateProfile(user.id, input.data);
    return new Response(null, { status: 204 });
  } catch (error) {
    log.error({ code: "PROFILE_UPDATE_FAILED", stack: (error as Error).stack }, "profile update");
    return Response.json(
      { error: { code: "INTERNAL", message: "Please try again." } },
      { status: 500 },
    );
  }
}
