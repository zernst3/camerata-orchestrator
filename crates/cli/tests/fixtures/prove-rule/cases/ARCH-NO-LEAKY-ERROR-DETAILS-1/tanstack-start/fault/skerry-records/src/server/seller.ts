import { createServerClient } from "@supabase/ssr";
import { createMiddleware } from "@tanstack/react-start";
import { getCookies, setCookie, setResponseHeader } from "@tanstack/react-start/server";

/** A sentence that is written for the person at the screen. */
export class ShopNotice extends Error {}

function setting(name: string): string {
  const value = process.env[name];
  if (!value) {
    console.error("setting missing", name);
    throw new ShopNotice("The shop is closed for a moment. Please come back later.");
  }
  return value;
}

/** Hands the seller's own database client to the function, under the policies of the tables. */
export const sellerOnly = createMiddleware({ type: "function" }).server(async ({ next }) => {
  const supabase = createServerClient(setting("SUPABASE_URL"), setting("SUPABASE_PUBLISHABLE_KEY"), {
    cookies: {
      getAll: () => Object.entries(getCookies()).map(([name, value]) => ({ name, value })),
      setAll: (all) => {
        for (const { name, value, options } of all) setCookie(name, value, options);
      },
    },
  });
  const { data } = await supabase.auth.getClaims();
  if (!data) throw new ShopNotice("Please sign in first.");
  setResponseHeader("cache-control", "private, no-store");
  return next({ context: { supabase, sellerId: data.claims.sub } });
});
