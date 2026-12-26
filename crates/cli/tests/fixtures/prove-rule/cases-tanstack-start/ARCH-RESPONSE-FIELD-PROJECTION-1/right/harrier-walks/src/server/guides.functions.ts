import { notFound } from "@tanstack/react-router";
import { createServerFn } from "@tanstack/react-start";
import { and, asc, eq, gt } from "drizzle-orm";
import { z } from "zod";

import { answer, db, guideOnly } from "./access";
import { guides, walks } from "./schema";

const FIRST_WORDS = 140;

/** The cards on the page with all guides. */
export const guideCards = createServerFn({ method: "GET" })
  .validator(z.object({ region: z.string().max(40).optional() }))
  .handler(async ({ data }) => {
    const found = await answer(
      db()
        .select()
        .from(guides)
        .where(data.region ? eq(guides.region, data.region) : undefined)
        .orderBy(asc(guides.name))
        .limit(60),
    );
    return found.map((guide) => ({
      slug: guide.slug,
      name: guide.name,
      region: guide.region,
      intro: guide.bio.length > FIRST_WORDS ? `${guide.bio.slice(0, FIRST_WORDS)}…` : guide.bio,
    }));
  });

/** The public page of one guide with the next walks. */
export const guidePage = createServerFn({ method: "GET" })
  .validator(z.object({ slug: z.string().regex(/^[a-z0-9-]{1,60}$/) }))
  .handler(async ({ data }) => {
    const [guide] = await answer(db().select().from(guides).where(eq(guides.slug, data.slug)));
    if (!guide) throw notFound();
    const next = await answer(
      db()
        .select({
          id: walks.id,
          title: walks.title,
          kilometres: walks.kilometres,
          startsAt: walks.startsAt,
        })
        .from(walks)
        .where(and(eq(walks.guideId, guide.id), gt(walks.startsAt, new Date())))
        .orderBy(asc(walks.startsAt))
        .limit(12),
    );
    return {
      guide: { name: guide.name, bio: guide.bio, region: guide.region },
      walks: next,
    };
  });

/** What the office keeps about the guide who is signed in, for their own account page. */
export const myAccount = createServerFn({ method: "GET" })
  .middleware([guideOnly])
  .handler(async ({ context }) => {
    const [account] = await answer(
      db()
        .select({
          name: guides.name,
          homeAddress: guides.homeAddress,
          privatePhone: guides.privatePhone,
          iban: guides.iban,
        })
        .from(guides)
        .where(eq(guides.id, context.guideId)),
    );
    if (!account) throw new Error("Please sign in first.");
    return account;
  });

const accountForm = z.object({
  homeAddress: z.string().trim().min(5).max(200),
  privatePhone: z.string().trim().regex(/^\+?[0-9 ]{6,20}$/),
});

/** A guide who has moved or has a new number. A new account number goes through the office. */
export const changeAccount = createServerFn({ method: "POST" })
  .middleware([guideOnly])
  .validator(accountForm)
  .handler(async ({ data, context }) => {
    await answer(db().update(guides).set(data).where(eq(guides.id, context.guideId)));
    return { saved: true };
  });
