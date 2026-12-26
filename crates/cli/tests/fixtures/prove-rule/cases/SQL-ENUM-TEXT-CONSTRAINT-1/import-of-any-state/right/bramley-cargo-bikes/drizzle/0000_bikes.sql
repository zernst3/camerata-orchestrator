CREATE TYPE "public"."bike_size" AS ENUM('two-children', 'four-children', 'flatbed');--> statement-breakpoint
CREATE TABLE "bikes" (
	"id" uuid PRIMARY KEY DEFAULT gen_random_uuid() NOT NULL,
	"frame_number" text NOT NULL,
	"model" text NOT NULL,
	"size" "bike_size" NOT NULL,
	"state" text DEFAULT 'available' NOT NULL,
	"day_price_cents" integer NOT NULL,
	"added_at" timestamp with time zone DEFAULT now() NOT NULL,
	CONSTRAINT "bikes_frame_number_unique" UNIQUE("frame_number"),
	CONSTRAINT "bikes_day_price_check" CHECK ("bikes"."day_price_cents" > 0),
	CONSTRAINT "bikes_state_check" CHECK ("bikes"."state" in ('available', 'rented', 'in-repair', 'retired'))
);
--> statement-breakpoint
CREATE TABLE "rentals" (
	"id" uuid PRIMARY KEY DEFAULT gen_random_uuid() NOT NULL,
	"bike_id" uuid NOT NULL,
	"email" text NOT NULL,
	"days" integer NOT NULL,
	"price_cents" integer NOT NULL,
	"checkout_id" text,
	"payment_status" text,
	"started_at" timestamp with time zone DEFAULT now() NOT NULL,
	"ended_at" timestamp with time zone,
	CONSTRAINT "rentals_checkout_id_unique" UNIQUE("checkout_id"),
	CONSTRAINT "rentals_days_check" CHECK ("rentals"."days" between 1 and 14)
);
--> statement-breakpoint
ALTER TABLE "rentals" ADD CONSTRAINT "rentals_bike_id_bikes_id_fk" FOREIGN KEY ("bike_id") REFERENCES "public"."bikes"("id") ON DELETE no action ON UPDATE no action;--> statement-breakpoint
CREATE INDEX "rentals_bike_idx" ON "rentals" USING btree ("bike_id");--> statement-breakpoint
CREATE UNIQUE INDEX "rentals_one_open_per_bike" ON "rentals" USING btree ("bike_id") WHERE "rentals"."ended_at" is null;