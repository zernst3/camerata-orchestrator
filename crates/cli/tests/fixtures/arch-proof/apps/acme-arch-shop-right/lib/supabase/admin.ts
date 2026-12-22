import { createClient } from "@supabase/supabase-js";
import { env } from "@/lib/env";

// Service role client for trusted server code only. Never import this from a client component.
export const supabaseAdmin = createClient(env.NEXT_PUBLIC_SUPABASE_URL, env.SUPABASE_SERVICE_ROLE_KEY, {
  auth: { persistSession: false },
});
