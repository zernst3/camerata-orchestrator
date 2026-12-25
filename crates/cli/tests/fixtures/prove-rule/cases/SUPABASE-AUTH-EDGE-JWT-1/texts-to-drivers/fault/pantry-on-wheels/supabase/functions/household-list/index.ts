import { withSupabase } from "npm:@supabase/server@1";

/** The planning tool of the depot fetches the households of one district before it packs the boxes. */

const DISTRICTS = ["harbour", "north-quay", "mill-road", "station"];

type Household = {
  id: string;
  family_name: string;
  street: string;
  door_code: string | null;
  adults: number;
  children: number;
  allergies: string[];
};

/** A box feeds two adults for a week, and three children count as two adults. */
function boxesFor(household: Household): number {
  return Math.ceil((household.adults + (household.children * 2) / 3) / 2);
}

export default {
  fetch: withSupabase({ auth: "secret:depot", cors: "disabled" }, async (request, ctx) => {
    const district = new URL(request.url).searchParams.get("district") ?? "";
    if (!DISTRICTS.includes(district)) {
      return Response.json({ problem: "district" }, { status: 400 });
    }
    const { data, error } = await ctx.supabaseAdmin
      .from("households")
      .select("id, family_name, street, door_code, adults, children, allergies")
      .eq("district", district)
      .eq("active", true)
      .order("street")
      .limit(1000)
      .overrideTypes<Household[], { merge: false }>();
    if (error) {
      console.error("households not loaded", error.code);
      return Response.json({ problem: "households" }, { status: 500 });
    }
    const households = data.map((household) => ({ ...household, boxes: boxesFor(household) }));
    return Response.json({
      district,
      boxes: households.reduce((sum, household) => sum + household.boxes, 0),
      households,
    });
  }),
};
