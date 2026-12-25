import { withSupabase } from "npm:@supabase/server@1";

/** A job in the database calls this every evening at six, for the tours of the next day. */

type Tour = {
  id: string;
  district: string;
  leaves_at: string;
  driver: { first_name: string; phone: string } | null;
};

const SENT_AT_ONCE = 5;

const clock = new Intl.DateTimeFormat("en-GB", {
  timeZone: "Europe/Dublin",
  hour: "2-digit",
  minute: "2-digit",
});

function setting(name: string): string {
  const value = Deno.env.get(name);
  if (!value) throw new Error(`The setting ${name} is missing.`);
  return value;
}

/** Midnight in Dublin is not midnight in UTC, so the day is asked for as a date. */
function tomorrow(): string {
  const day = new Date(Date.now() + 24 * 60 * 60 * 1000);
  return new Intl.DateTimeFormat("en-CA", { timeZone: "Europe/Dublin" }).format(day);
}

async function sendText(to: string, text: string): Promise<boolean> {
  const account = setting("TWILIO_ACCOUNT_SID");
  const answer = await fetch(
    `https://api.twilio.com/2010-04-01/Accounts/${account}/Messages.json`,
    {
      method: "POST",
      headers: {
        authorization: `Basic ${btoa(`${account}:${setting("TWILIO_AUTH_TOKEN")}`)}`,
      },
      body: new URLSearchParams({ To: to, From: setting("TWILIO_NUMBER"), Body: text }),
      signal: AbortSignal.timeout(10_000),
    },
  );
  return answer.ok;
}

async function remind(tour: Tour): Promise<boolean> {
  if (!tour.driver) return false;
  const text =
    `Hello ${tour.driver.first_name}, your tour through ${tour.district} ` +
    `leaves the pantry tomorrow at ${clock.format(new Date(tour.leaves_at))}. Thank you!`;
  try {
    return await sendText(tour.driver.phone, text);
  } catch (error) {
    console.error("text not sent", tour.id, error instanceof Error ? error.name : "unknown");
    return false;
  }
}

export default {
  fetch: withSupabase({ auth: "secret:automations", cors: "disabled" }, async (_request, ctx) => {
    const { data, error } = await ctx.supabaseAdmin
      .from("tours")
      .select("id, district, leaves_at, driver:drivers (first_name, phone)")
      .eq("day", tomorrow())
      .eq("cancelled", false)
      .order("leaves_at")
      .limit(100)
      .overrideTypes<Tour[], { merge: false }>();
    if (error) {
      console.error("tours not loaded", error.code);
      return Response.json({ problem: "tours" }, { status: 500 });
    }
    let sent = 0;
    for (let n = 0; n < data.length; n += SENT_AT_ONCE) {
      const results = await Promise.all(data.slice(n, n + SENT_AT_ONCE).map(remind));
      sent += results.filter(Boolean).length;
    }
    return Response.json({ tours: data.length, sent });
  }),
};
