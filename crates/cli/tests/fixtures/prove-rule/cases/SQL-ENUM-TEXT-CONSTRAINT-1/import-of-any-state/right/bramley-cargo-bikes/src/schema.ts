import { sql } from "drizzle-orm";
import {
  check,
  index,
  integer,
  pgEnum,
  pgTable,
  text,
  timestamp,
  uniqueIndex,
  uuid,
} from "drizzle-orm/pg-core";

export const BIKE_STATES = ["available", "rented", "in-repair", "retired"] as const;
export type BikeState = (typeof BIKE_STATES)[number];

export const bikeSize = pgEnum("bike_size", ["two-children", "four-children", "flatbed"]);

export const bikes = pgTable(
  "bikes",
  {
    id: uuid("id").primaryKey().defaultRandom(),
    frameNumber: text("frame_number").notNull().unique(),
    model: text("model").notNull(),
    size: bikeSize("size").notNull(),
    state: text("state", { enum: BIKE_STATES }).notNull().default("available"),
    dayPriceCents: integer("day_price_cents").notNull(),
    addedAt: timestamp("added_at", { withTimezone: true }).notNull().defaultNow(),
  },
  (bike) => [
    check("bikes_day_price_check", sql`${bike.dayPriceCents} > 0`),
    check("bikes_state_check", sql`${bike.state} in ('available', 'rented', 'in-repair', 'retired')`),
  ],
);

export const rentals = pgTable(
  "rentals",
  {
    id: uuid("id").primaryKey().defaultRandom(),
    bikeId: uuid("bike_id")
      .notNull()
      .references(() => bikes.id),
    email: text("email").notNull(),
    days: integer("days").notNull(),
    priceCents: integer("price_cents").notNull(),
    checkoutId: text("checkout_id").unique(),
    /** What Stripe calls the payment at the moment, as its last event said it. */
    paymentStatus: text("payment_status"),
    startedAt: timestamp("started_at", { withTimezone: true }).notNull().defaultNow(),
    endedAt: timestamp("ended_at", { withTimezone: true }),
  },
  (rental) => [
    check("rentals_days_check", sql`${rental.days} between 1 and 14`),
    index("rentals_bike_idx").on(rental.bikeId),
    uniqueIndex("rentals_one_open_per_bike")
      .on(rental.bikeId)
      .where(sql`${rental.endedAt} is null`),
  ],
);
