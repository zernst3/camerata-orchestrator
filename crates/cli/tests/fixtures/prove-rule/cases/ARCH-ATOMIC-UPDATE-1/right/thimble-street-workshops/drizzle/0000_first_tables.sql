CREATE TABLE "fabric_cuts" (
	"id" uuid PRIMARY KEY NOT NULL,
	"fabric_id" uuid NOT NULL,
	"guest_id" uuid NOT NULL,
	"centimetres" integer NOT NULL,
	"set_aside_at" timestamp with time zone DEFAULT now() NOT NULL
);
--> statement-breakpoint
CREATE TABLE "fabrics" (
	"id" uuid PRIMARY KEY DEFAULT gen_random_uuid() NOT NULL,
	"name" text NOT NULL,
	"centimetres_left" integer NOT NULL
);
--> statement-breakpoint
CREATE TABLE "guests" (
	"id" uuid PRIMARY KEY DEFAULT gen_random_uuid() NOT NULL,
	"name" text NOT NULL,
	"email" text NOT NULL,
	CONSTRAINT "guests_email_unique" UNIQUE("email")
);
--> statement-breakpoint
CREATE TABLE "logins" (
	"token_hash" text PRIMARY KEY NOT NULL,
	"guest_id" uuid NOT NULL,
	"expires_at" timestamp with time zone NOT NULL
);
--> statement-breakpoint
CREATE TABLE "seats_booked" (
	"workshop_id" uuid NOT NULL,
	"guest_id" uuid NOT NULL,
	"seats" integer NOT NULL,
	"booked_at" timestamp with time zone DEFAULT now() NOT NULL,
	CONSTRAINT "seats_booked_pk" PRIMARY KEY("workshop_id","guest_id")
);
--> statement-breakpoint
CREATE TABLE "workshops" (
	"id" uuid PRIMARY KEY DEFAULT gen_random_uuid() NOT NULL,
	"title" text NOT NULL,
	"teacher" text NOT NULL,
	"starts_at" timestamp with time zone NOT NULL,
	"seats_left" integer NOT NULL
);
--> statement-breakpoint
ALTER TABLE "fabric_cuts" ADD CONSTRAINT "fabric_cuts_fabric_id_fabrics_id_fk" FOREIGN KEY ("fabric_id") REFERENCES "public"."fabrics"("id") ON DELETE no action ON UPDATE no action;--> statement-breakpoint
ALTER TABLE "fabric_cuts" ADD CONSTRAINT "fabric_cuts_guest_id_guests_id_fk" FOREIGN KEY ("guest_id") REFERENCES "public"."guests"("id") ON DELETE no action ON UPDATE no action;--> statement-breakpoint
ALTER TABLE "logins" ADD CONSTRAINT "logins_guest_id_guests_id_fk" FOREIGN KEY ("guest_id") REFERENCES "public"."guests"("id") ON DELETE cascade ON UPDATE no action;--> statement-breakpoint
ALTER TABLE "seats_booked" ADD CONSTRAINT "seats_booked_workshop_id_workshops_id_fk" FOREIGN KEY ("workshop_id") REFERENCES "public"."workshops"("id") ON DELETE no action ON UPDATE no action;--> statement-breakpoint
ALTER TABLE "seats_booked" ADD CONSTRAINT "seats_booked_guest_id_guests_id_fk" FOREIGN KEY ("guest_id") REFERENCES "public"."guests"("id") ON DELETE no action ON UPDATE no action;--> statement-breakpoint
CREATE INDEX "fabric_cuts_by_guest" ON "fabric_cuts" USING btree ("guest_id");--> statement-breakpoint
CREATE INDEX "seats_booked_by_guest" ON "seats_booked" USING btree ("guest_id");
