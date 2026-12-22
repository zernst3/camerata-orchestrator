import "server-only";
import { cookies } from "next/headers";
import { createServerClient } from "@supabase/ssr";

/** The client acts as the caller, so row level security applies. */
export async function signedIn() {
  const store = await cookies();
  const supabase = createServerClient(process.env.SUPABASE_URL!, process.env.SUPABASE_ANON_KEY!, {
    cookies: {
      getAll: () => store.getAll(),
      setAll: (all) => all.forEach(({ name, value, options }) => store.set(name, value, options)),
    },
  });
  const { data } = await supabase.auth.getUser();
  return { supabase, user: data.user };
}
