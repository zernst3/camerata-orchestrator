import { createClient } from "@supabase/supabase-js";

const supabase = createClient(process.env.SUPABASE_URL!, process.env.SUPABASE_PUBLISHABLE_KEY!);

// A route handler on the server that changes where a team's money is paid out.
export async function POST(request: Request) {
  const jwt = request.headers.get("authorization")?.replace("Bearer ", "") ?? "";
  const { data: caller } = await supabase.auth.getClaims(jwt);
  if (!caller) return new Response("sign in", { status: 401 });

  const { data: level } = await supabase.auth.mfa.getAuthenticatorAssuranceLevel(jwt);
  if (level?.currentLevel !== "aal2") {
    return new Response("second factor needed", { status: 403 });
  }
  return changePayoutAccount(caller.claims.sub, await request.json());
}

declare function changePayoutAccount(userId: string, body: unknown): Promise<Response>;
