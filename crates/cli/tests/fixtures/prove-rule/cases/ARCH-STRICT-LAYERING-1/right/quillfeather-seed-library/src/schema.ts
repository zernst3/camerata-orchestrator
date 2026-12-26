import { sql } from "drizzle-orm";
import { check, date, index, integer, pgTable, text, timestamp, uniqueIndex, uuid } from "drizzle-orm/pg-core";

export const members = pgTable("members", {
  id: uuid("id").primaryKey().defaultRandom(),
  name: text("name").notNull(),
  email: text("email").notNull().unique(),
});

export const sessions = pgTable("sessions", {
  tokenHash: text("token_hash").primaryKey(),
  memberId: uuid("member_id").notNull().references(() => members.id, { onDelete: "cascade" }),
  expiresAt: timestamp("expires_at", { withTimezone: true }).notNull(),
});

export const seeds = pgTable(
  "seeds",
  {
    id: uuid("id").primaryKey().defaultRandom(),
    name: text("name").notNull(),
    sowFromMonth: integer("sow_from_month").notNull(),
    packets: integer("packets").notNull(),
  },
  (table) => [
    index("seeds_by_month").on(table.sowFromMonth, table.name),
    check("packets_not_negative", sql`${table.packets} >= 0`),
  ],
);

export const loans = pgTable(
  "loans",
  {
    id: uuid("id").primaryKey().defaultRandom(),
    memberId: uuid("member_id").notNull().references(() => members.id),
    seedId: uuid("seed_id").notNull().references(() => seeds.id),
    takenOn: date("taken_on").notNull().default(sql`current_date`),
    broughtBackOn: date("brought_back_on"),
  },
  (table) => [
    index("loans_by_member").on(table.memberId, table.takenOn),
    // A member has one open packet of each seed at a time.
    uniqueIndex("one_open_loan").on(table.memberId, table.seedId).where(sql`${table.broughtBackOn} is null`),
  ],
);
