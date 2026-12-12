import { createClient } from "@supabase/supabase-js";

// The app's Supabase client.
export const supabase = createClient(
  import.meta.env.VITE_SUPABASE_URL,
  import.meta.env.VITE_SUPABASE_ANON_KEY, // planted: browser-client-uses-anon-key-twin
);
