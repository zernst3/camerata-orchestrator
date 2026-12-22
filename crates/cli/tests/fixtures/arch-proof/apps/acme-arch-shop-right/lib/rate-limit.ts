import { supabaseAdmin } from "@/lib/supabase/admin";

const WINDOW_SECONDS = 60;
const MAX_REQUESTS = 5;

export async function checkRateLimit(key: string): Promise<boolean> {
  const { data, error } = await supabaseAdmin.rpc("hit_rate_limit", {
    p_key: key,
    p_window_seconds: WINDOW_SECONDS,
    p_max: MAX_REQUESTS,
  });
  if (error) throw error;
  return data === true;
}
