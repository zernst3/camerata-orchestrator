import { index, integer, pgTable, text, timestamp, uuid } from "drizzle-orm/pg-core";

/** The people who lead the walks. The office pays them after each month. */
export const guides = pgTable("guides", {
  id: uuid("id").primaryKey().defaultRandom(),
  slug: text("slug").notNull().unique(),
  name: text("name").notNull(),
  bio: text("bio").notNull(),
  region: text("region").notNull(),
  homeAddress: text("home_address").notNull(),
  privatePhone: text("private_phone").notNull(),
  iban: text("iban").notNull(),
});

export const guideSessions = pgTable("guide_sessions", {
  tokenHash: text("token_hash").primaryKey(),
  guideId: uuid("guide_id")
    .notNull()
    .references(() => guides.id, { onDelete: "cascade" }),
  expiresAt: timestamp("expires_at", { withTimezone: true }).notNull(),
});

export const walks = pgTable(
  "walks",
  {
    id: uuid("id").primaryKey().defaultRandom(),
    guideId: uuid("guide_id")
      .notNull()
      .references(() => guides.id),
    title: text("title").notNull(),
    kilometres: integer("kilometres").notNull(),
    startsAt: timestamp("starts_at", { withTimezone: true }).notNull(),
  },
  (table) => [index("walks_guide_start").on(table.guideId, table.startsAt)],
);
