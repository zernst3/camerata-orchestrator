import { sql } from "drizzle-orm";
import { boolean, check, index, integer, pgTable, text, timestamp, uuid } from "drizzle-orm/pg-core";

export const boatClasses = ["single", "double", "four", "eight"] as const;

export const clubs = pgTable("clubs", {
  id: uuid("id").primaryKey().defaultRandom(),
  name: text("name").notNull().unique(),
});

export const clubSessions = pgTable("club_sessions", {
  tokenHash: text("token_hash").primaryKey(),
  clubId: uuid("club_id").notNull().references(() => clubs.id, { onDelete: "cascade" }),
  expiresAt: timestamp("expires_at", { withTimezone: true }).notNull(),
});

export const regattas = pgTable("regattas", {
  id: uuid("id").primaryKey().defaultRandom(),
  title: text("title").notNull(),
  startsAt: timestamp("starts_at", { withTimezone: true }).notNull(),
  entriesCloseAt: timestamp("entries_close_at", { withTimezone: true }).notNull(),
  entryFeeCents: integer("entry_fee_cents").notNull(),
});

/** One boat of a club in one regatta. The office notes the fee when the transfer arrives. */
export const entries = pgTable(
  "entries",
  {
    id: uuid("id").primaryKey().defaultRandom(),
    regattaId: uuid("regatta_id").notNull().references(() => regattas.id),
    clubId: uuid("club_id").notNull().references(() => clubs.id),
    boatName: text("boat_name").notNull(),
    boatClass: text("boat_class", { enum: boatClasses }).notNull(),
    crew: text("crew").array().notNull(),
    feeCents: integer("fee_cents").notNull(),
    feePaid: boolean("fee_paid").notNull().default(false),
    createdAt: timestamp("created_at", { withTimezone: true }).notNull().defaultNow(),
  },
  (table) => [
    index("entries_by_regatta").on(table.regattaId),
    index("entries_by_club").on(table.clubId),
    check("fee_not_negative", sql`${table.feeCents} >= 0`),
  ],
);
