import { createMiddleware } from "@tanstack/react-start";
import { setResponseHeader } from "@tanstack/react-start/server";

import { currentPerson } from "./people.server";

export const signedIn = createMiddleware({ type: "function" }).server(async ({ next }) => {
  const person = await currentPerson();
  if (!person) throw new Error("Please sign in first.");
  setResponseHeader("cache-control", "private, no-store");
  return next({ context: { person } });
});

export const managerOnly = createMiddleware({ type: "function" })
  .middleware([signedIn])
  .server(async ({ next, context }) => {
    if (context.person.role !== "manager") throw new Error("Only managers can do this.");
    return next();
  });
