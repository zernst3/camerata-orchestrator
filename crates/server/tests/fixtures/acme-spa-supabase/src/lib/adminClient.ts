import { createClient } from "@supabase/supabase-js";

// The Supabase client for the admin screen.
export const adminClient = createClient(
  import.meta.env.VITE_SUPABASE_URL,
  import.meta.env.VITE_SUPABASE_SERVICE_ROLE_KEY, // planted: admin-client-uses-service-role-key-in-browser
);
