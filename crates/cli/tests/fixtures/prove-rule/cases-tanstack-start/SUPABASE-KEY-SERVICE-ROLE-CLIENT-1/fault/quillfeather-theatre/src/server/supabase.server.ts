import { createServerClient } from "@supabase/ssr";
import { createClient } from "@supabase/supabase-js";
import { getCookies, setCookie } from "@tanstack/react-start/server";

export function setting(name: string): string {
  const value = process.env[name];
  if (!value) {
    console.error("setting missing", name);
    throw new Error("The theatre's site is not available right now.");
  }
  return value;
}

/** Works with the rights of the person who sent the request. */
export function visitorClient() {
  return createServerClient(setting("SUPABASE_URL"), setting("SUPABASE_PUBLISHABLE_KEY"), {
    cookies: {
      getAll: () => Object.entries(getCookies()).map(([name, value]) => ({ name, value })),
      setAll: (all) => {
        for (const { name, value, options } of all) setCookie(name, value, options);
      },
    },
  });
}

/** For invitations, which nobody can send with their own rights. */
export function officeClient() {
  return createClient(setting("SUPABASE_URL"), setting("SUPABASE_SERVICE_ROLE_KEY"), {
    auth: { persistSession: false, autoRefreshToken: false },
  });
}
