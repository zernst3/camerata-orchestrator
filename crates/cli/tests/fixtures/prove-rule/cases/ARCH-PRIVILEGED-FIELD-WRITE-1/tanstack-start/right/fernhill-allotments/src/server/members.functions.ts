import { createServerFn } from "@tanstack/react-start";
import { and, eq, ne } from "drizzle-orm";
import { z } from "zod";

import { answer, db, memberOnly, stewardOnly } from "./access";
import { members } from "./schema";

/** The member's own page. */
export const myProfile = createServerFn({ method: "GET" })
  .middleware([memberOnly])
  .handler(async ({ context }) => {
    const [profile] = await answer(
      db()
        .select({
          displayName: members.displayName,
          about: members.about,
          newsletter: members.newsletter,
          joinedOn: members.joinedOn,
        })
        .from(members)
        .where(eq(members.id, context.member.id)),
    );
    if (!profile) throw new Error("Please sign in first.");
    return profile;
  });

const profileChange = z.object({
  displayName: z.string().trim().min(1).max(60).optional(),
  about: z.string().max(500).optional(),
  newsletter: z.boolean().optional(),
});

/** Saves what a member changed on their own page. Only the fields that changed are sent. */
export const changeProfile = createServerFn({ method: "POST" })
  .middleware([memberOnly])
  .validator(profileChange)
  .handler(async ({ data, context }) => {
    const [saved] = await answer(
      db()
        .update(members)
        .set(data)
        .where(eq(members.id, context.member.id))
        .returning({ displayName: members.displayName }),
    );
    return { displayName: saved?.displayName ?? "" };
  });

/** The people a steward can appoint, one page after the other. */
export const growers = createServerFn({ method: "GET" })
  .middleware([stewardOnly])
  .validator(z.object({ page: z.number().int().min(1).max(100) }))
  .handler(async ({ data }) => {
    return answer(
      db()
        .select({ id: members.id, displayName: members.displayName, email: members.email })
        .from(members)
        .where(eq(members.role, "grower"))
        .orderBy(members.displayName, members.id)
        .limit(40)
        .offset((data.page - 1) * 40),
    );
  });

/** A steward appoints another one or takes the office back, but never their own. */
export const setRole = createServerFn({ method: "POST" })
  .middleware([stewardOnly])
  .validator(z.object({ memberId: z.uuid(), role: z.enum(["grower", "steward"]) }))
  .handler(async ({ data, context }) => {
    const changed = await answer(
      db()
        .update(members)
        .set({ role: data.role })
        .where(and(eq(members.id, data.memberId), ne(members.id, context.member.id)))
        .returning({ role: members.role }),
    );
    if (!changed[0]) throw new Error("This member can't be changed.");
    return changed[0];
  });
