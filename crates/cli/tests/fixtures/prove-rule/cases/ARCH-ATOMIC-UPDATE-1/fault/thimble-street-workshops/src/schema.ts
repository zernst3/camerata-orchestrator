import { index, integer, pgTable, primaryKey, text, timestamp, uuid } from "drizzle-orm/pg-core";

export const guests = pgTable("guests", {
  id: uuid("id").primaryKey().defaultRandom(),
  name: text("name").notNull(),
  email: text("email").notNull().unique(),
});

export const logins = pgTable("logins", {
  tokenHash: text("token_hash").primaryKey(),
  guestId: uuid("guest_id")
    .notNull()
    .references(() => guests.id, { onDelete: "cascade" }),
  expiresAt: timestamp("expires_at", { withTimezone: true }).notNull(),
});

export const workshops = pgTable("workshops", {
  id: uuid("id").primaryKey().defaultRandom(),
  title: text("title").notNull(),
  teacher: text("teacher").notNull(),
  startsAt: timestamp("starts_at", { withTimezone: true }).notNull(),
  seatsLeft: integer("seats_left").notNull(),
});

/** One guest's seats in one workshop, for themselves and whoever they bring. */
export const seatsBooked = pgTable(
  "seats_booked",
  {
    workshopId: uuid("workshop_id")
      .notNull()
      .references(() => workshops.id),
    guestId: uuid("guest_id")
      .notNull()
      .references(() => guests.id),
    seats: integer("seats").notNull(),
    bookedAt: timestamp("booked_at", { withTimezone: true }).notNull().defaultNow(),
  },
  (table) => [
    primaryKey({ name: "seats_booked_pk", columns: [table.workshopId, table.guestId] }),
    index("seats_booked_by_guest").on(table.guestId),
  ],
);

export const fabrics = pgTable("fabrics", {
  id: uuid("id").primaryKey().defaultRandom(),
  name: text("name").notNull(),
  centimetresLeft: integer("centimetres_left").notNull(),
});

/** A piece that is cut off the roll and waits in the shop. */
export const fabricCuts = pgTable(
  "fabric_cuts",
  {
    id: uuid("id").primaryKey(),
    fabricId: uuid("fabric_id")
      .notNull()
      .references(() => fabrics.id),
    guestId: uuid("guest_id")
      .notNull()
      .references(() => guests.id),
    centimetres: integer("centimetres").notNull(),
    setAsideAt: timestamp("set_aside_at", { withTimezone: true }).notNull().defaultNow(),
  },
  (table) => [index("fabric_cuts_by_guest").on(table.guestId)],
);
