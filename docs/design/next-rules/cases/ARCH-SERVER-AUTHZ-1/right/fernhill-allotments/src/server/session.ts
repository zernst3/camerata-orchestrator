import { createMiddleware } from "@tanstack/react-start";
import { setResponseHeader } from "@tanstack/react-start/server";
import { z } from "zod";

import { currentPerson } from "./people.server";

/** Our treasurers have a plot of their own. They choose at the top of the page what they are here for. */
export const ACTING_AS = "fernhill.acting-as";

export const signedIn = createMiddleware({ type: "function" }).server(async ({ next }) => {
  const person = await currentPerson();
  if (!person) throw new Error("Please sign in first.");
  setResponseHeader("cache-control", "private, no-store");
  return next({ context: { person } });
});

export const asTreasurer = createMiddleware({ type: "function" })
  .middleware([signedIn])
  .client(async ({ next }) =>
    next({ sendContext: { actingAs: localStorage.getItem(ACTING_AS) ?? "gardener" } }),
  )
  .server(async ({ next, context }) => {
    const role = z.enum(["gardener", "treasurer"]).parse(context.actingAs);
    if (role !== "treasurer" || !context.person.roles.includes(role)) {
      throw new Error("Only for the treasurer.");
    }
    return next();
  });

const zones = Intl.supportedValuesOf("timeZone");

/** Some gardeners spend the winter elsewhere. The days of the calendar follow the clock they see. */
export const withTheirClock = createMiddleware({ type: "function" })
  .client(async ({ next }) =>
    next({ sendContext: { zone: Intl.DateTimeFormat().resolvedOptions().timeZone } }),
  )
  .server(async ({ next, context }) => {
    const zone = zones.includes(context.zone) ? context.zone : "Europe/London";
    return next({ context: { zone } });
  });
