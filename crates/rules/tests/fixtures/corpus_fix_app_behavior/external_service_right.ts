// lib/supabase/client.ts
export const browserClient = () => createBrowserClient(env.SUPABASE_URL, env.SUPABASE_PUBLISHABLE_KEY);

// lib/supabase/server.ts
export const serverClient = async () =>
  createServerClient(env.SUPABASE_URL, env.SUPABASE_PUBLISHABLE_KEY, { cookies: await cookieMethods() });

// lib/supabase/admin.ts
export const adminClient = () =>
  createClient(env.SUPABASE_URL, env.SUPABASE_SECRET_KEY, { auth: { persistSession: false } });
