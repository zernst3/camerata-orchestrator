import { createServerClient } from "@supabase/ssr";
import { createClient } from "@supabase/supabase-js";
import { getCookies, setCookie } from "@tanstack/react-start/server";

function setting(name: string): string {
  const value = process.env[name];
  if (!value) {
    console.error("setting missing", name);
    throw new Error("The practice book is not available right now.");
  }
  return value;
}

/** The account behind the request, from the checked token in its cookies. */
export async function signedInUser(): Promise<string | null> {
  const supabase = createServerClient(setting("SUPABASE_URL"), setting("SUPABASE_PUBLISHABLE_KEY"), {
    cookies: {
      getAll: () => Object.entries(getCookies()).map(([name, value]) => ({ name, value })),
      setAll: (all) => {
        for (const { name, value, options } of all) setCookie(name, value, options);
      },
    },
  });
  const { data } = await supabase.auth.getClaims();
  return data?.claims.sub ?? null;
}

/** The tables of the practices are closed to the browser. All work on them goes through here. */
export function practiceBook() {
  return createClient(setting("SUPABASE_URL"), setting("SUPABASE_SECRET_KEY"), {
    auth: { persistSession: false, autoRefreshToken: false },
  });
}
