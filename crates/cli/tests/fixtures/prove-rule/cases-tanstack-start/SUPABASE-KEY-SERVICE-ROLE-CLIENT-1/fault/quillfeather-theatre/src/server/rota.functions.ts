import { createMiddleware, createServerFn } from "@tanstack/react-start";
import { setResponseHeader } from "@tanstack/react-start/server";
import { z } from "zod";

import { officeClient, setting, visitorClient } from "./supabase.server";

/** Lets a call pass when the caller runs the front of house. */
const houseManager = createMiddleware({ type: "function" }).server(async ({ next }) => {
  const supabase = visitorClient();
  const { data: token } = await supabase.auth.getClaims();
  if (!token) throw new Error("Please sign in first.");
  const { data: team } = await supabase
    .from("house_managers")
    .select("user_id")
    .eq("user_id", token.claims.sub)
    .maybeSingle();
  if (!team) throw new Error("Only the house managers can do this.");
  setResponseHeader("cache-control", "private, no-store");
  return next();
});

/** What the rota board needs for its own connection, so that it can follow changes live. */
export const boardConnection = createServerFn({ method: "GET" }).handler(async () => {
  return {
    url: setting("SUPABASE_URL"),
    key: setting("SUPABASE_SERVICE_ROLE_KEY"),
  };
});

const invitation = z.object({
  email: z.email().max(200),
  part: z.enum(["usher", "bar", "cloakroom"]),
});

/** A house manager invites a new volunteer, who gets a mail with a link to sign in. */
export const inviteVolunteer = createServerFn({ method: "POST" })
  .middleware([houseManager])
  .validator(invitation)
  .handler(async ({ data }) => {
    const { error } = await officeClient().auth.admin.inviteUserByEmail(data.email, {
      data: { part: data.part },
      redirectTo: `${setting("SITE_ORIGIN")}/welcome`,
    });
    if (error) {
      console.error("invitation failed", error.code ?? error.status);
      throw new Error("The invitation could not be sent. Please check the address.");
    }
    return { invited: true };
  });
