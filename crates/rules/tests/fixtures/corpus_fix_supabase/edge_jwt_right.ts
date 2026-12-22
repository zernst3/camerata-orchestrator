// supabase/functions/send-digest/index.ts
import { withSupabase } from "npm:@supabase/server";
import { sendDigest } from "../_shared/digest.ts";

export default {
  fetch: withSupabase({ auth: ["user", "secret"] }, async (req) => {
    const { teamId } = await req.json();
    await sendDigest(teamId);
    return Response.json({ sent: true });
  }),
};
