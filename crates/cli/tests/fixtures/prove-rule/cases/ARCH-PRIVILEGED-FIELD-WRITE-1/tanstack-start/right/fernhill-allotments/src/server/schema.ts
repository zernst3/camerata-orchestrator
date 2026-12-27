import { boolean, date, pgTable, text, timestamp, uuid } from "drizzle-orm/pg-core";

/** One row for each account. The sign-up page is open to everybody and makes growers. */
export const members = pgTable("members", {
  id: uuid("id").primaryKey().defaultRandom(),
  email: text("email").notNull().unique(),
  displayName: text("display_name").notNull(),
  about: text("about").notNull().default(""),
  newsletter: boolean("newsletter").notNull().default(false),
  /** Stewards give out plots, see every member's address and appoint other stewards. */
  role: text("role", { enum: ["grower", "steward"] }).notNull().default("grower"),
  joinedOn: date("joined_on").notNull().defaultNow(),
});

export const sessions = pgTable("sessions", {
  tokenHash: text("token_hash").primaryKey(),
  memberId: uuid("member_id")
    .notNull()
    .references(() => members.id, { onDelete: "cascade" }),
  expiresAt: timestamp("expires_at", { withTimezone: true }).notNull(),
});
