import { createClient } from "@supabase/supabase-js";

// The browser client uses the anon key, which is meant to ship to every visitor.
export const supabase = createClient(
  import.meta.env.VITE_SUPABASE_URL,
  import.meta.env.VITE_SUPABASE_ANON_KEY,
);
