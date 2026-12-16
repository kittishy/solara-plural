CREATE TABLE public."continuity_records" (
	"id" text PRIMARY KEY NOT NULL,
	"system_id" text NOT NULL,
	"member_id" text,
	"kind" text NOT NULL,
	"title" text NOT NULL,
	"body" text DEFAULT '' NOT NULL,
	"date" text,
	"extra" text DEFAULT '{}' NOT NULL,
	"created_at" timestamp DEFAULT now() NOT NULL,
	"updated_at" timestamp DEFAULT now() NOT NULL
);
--> statement-breakpoint
ALTER TABLE public.continuity_records ENABLE ROW LEVEL SECURITY;
--> statement-breakpoint
REVOKE ALL ON TABLE public.continuity_records FROM PUBLIC;
--> statement-breakpoint
-- Only the trusted server role may access records. The server enforces
-- system ownership; Supabase clients must never query the table directly.
DO $continuity$
BEGIN
  IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'anon') THEN
    REVOKE ALL ON TABLE public.continuity_records FROM anon;
  END IF;
  IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'authenticated') THEN
    REVOKE ALL ON TABLE public.continuity_records FROM authenticated;
  END IF;
  IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'solara_app') THEN
    GRANT SELECT, INSERT, UPDATE, DELETE ON TABLE public.continuity_records TO solara_app;
    CREATE POLICY continuity_server ON public.continuity_records
      FOR ALL TO solara_app USING (true) WITH CHECK (true);
  END IF;
END
$continuity$;
--> statement-breakpoint
ALTER TABLE "continuity_records" ADD CONSTRAINT "continuity_records_system_id_systems_id_fk" FOREIGN KEY ("system_id") REFERENCES "public"."systems"("id") ON DELETE cascade ON UPDATE no action;--> statement-breakpoint
ALTER TABLE "continuity_records" ADD CONSTRAINT "continuity_records_member_id_members_id_fk" FOREIGN KEY ("member_id") REFERENCES "public"."members"("id") ON DELETE set null ON UPDATE no action;--> statement-breakpoint
CREATE INDEX "idx_continuity_records_system_created" ON "continuity_records" USING btree ("system_id","created_at");--> statement-breakpoint
CREATE INDEX "idx_continuity_records_system_kind" ON "continuity_records" USING btree ("system_id","kind");--> statement-breakpoint
CREATE INDEX "idx_continuity_records_member_id" ON "continuity_records" USING btree ("member_id");