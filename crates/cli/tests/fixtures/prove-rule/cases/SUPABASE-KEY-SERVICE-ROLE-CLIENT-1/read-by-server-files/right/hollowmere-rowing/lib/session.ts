import "server-only";

import { createServerClient } from "@supabase/ssr";
import { cookies } from "next/headers";

export type Caller = { id: string; part: "rower" | "coach" | "captain" };

/** The member behind this request, from a checked token and the club's own list. */
export async function signedInMember(): Promise<Caller | null> {
  const url = process.env.NEXT_PUBLIC_SUPABASE_URL;
  const key = process.env.NEXT_PUBLIC_SUPABASE_ANON_KEY;
  if (!url || !key) throw new Error("The Supabase settings are missing.");
  const jar = await cookies();
  const supabase = createServerClient(url, key, {
    cookies: {
      getAll: () => jar.getAll(),
      setAll: (all) => {
        for (const { name, value, options } of all) jar.set(name, value, options);
      },
    },
  });
  const { data: claims } = await supabase.auth.getClaims();
  if (!claims) return null;
  const { data, error } = await supabase
    .from("members")
    .select("id, part")
    .eq("id", claims.claims.sub)
    .maybeSingle();
  if (error) throw error;
  return data;
}
