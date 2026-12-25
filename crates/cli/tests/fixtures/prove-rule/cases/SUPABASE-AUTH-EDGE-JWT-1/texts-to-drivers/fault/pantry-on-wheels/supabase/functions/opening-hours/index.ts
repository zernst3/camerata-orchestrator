import { withSupabase } from "npm:@supabase/server@1";

/** The website and the poster at the door (through a QR code) show when the pantry is open. */
export default {
  fetch: withSupabase({ auth: "none" }, async (_request, ctx) => {
    const { data, error } = await ctx.supabase
      .from("opening_hours")
      .select("weekday, opens_at, closes_at, note")
      .order("weekday");
    if (error) {
      console.error("opening hours not loaded", error.code);
      return Response.json({ problem: "opening-hours" }, { status: 500 });
    }
    return Response.json(
      { hours: data },
      { headers: { "cache-control": "public, max-age=300" } },
    );
  }),
};
