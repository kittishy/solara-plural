-- Solara Plural: journaled re-apply of the manual 0003 hardening migration.
--
-- 0003_solara_db_hardening.sql was applied to production by hand but never
-- entered the Drizzle journal, so `drizzle-kit migrate` on a fresh database
-- skipped it entirely (missing indexes + composite PK + schema_version
-- marker, which then fails the production build gate). This forward-only
-- migration re-states the same changes idempotently: every statement is a
-- no-op on a database where the hardening already landed manually.
DO $$
BEGIN
  IF NOT EXISTS (
    SELECT 1 FROM pg_constraint
    WHERE conrelid = 'public.chat_channel_reads'::regclass
      AND conname = 'pk_chat_channel_reads'
  ) THEN
    ALTER TABLE public.chat_channel_reads
      ADD CONSTRAINT pk_chat_channel_reads PRIMARY KEY USING INDEX ux_chat_channel_reads;
  END IF;
END $$;
--> statement-breakpoint
CREATE INDEX IF NOT EXISTS idx_alter_pairings_member_a_id
  ON public.alter_partner_pairings (member_a_id);
--> statement-breakpoint
CREATE INDEX IF NOT EXISTS idx_alter_pairings_member_b_id
  ON public.alter_partner_pairings (member_b_id);
--> statement-breakpoint
CREATE INDEX IF NOT EXISTS idx_chat_channel_reads_channel_id
  ON public.chat_channel_reads (channel_id);
--> statement-breakpoint
CREATE INDEX IF NOT EXISTS idx_admin_announcements_author_system_id
  ON public.admin_announcements (author_system_id);
--> statement-breakpoint
CREATE INDEX IF NOT EXISTS idx_app_settings_updated_by_system_id
  ON public.app_settings (updated_by_system_id);
--> statement-breakpoint
CREATE INDEX IF NOT EXISTS idx_notifications_actor_system_id
  ON public.notifications (actor_system_id);
--> statement-breakpoint
CREATE INDEX IF NOT EXISTS idx_bucket_items_created_by_system_id
  ON public.partnership_bucket_items (created_by_system_id);
--> statement-breakpoint
CREATE INDEX IF NOT EXISTS idx_partnership_notes_author_system_id
  ON public.partnership_notes (author_system_id);
--> statement-breakpoint
CREATE INDEX IF NOT EXISTS idx_friend_member_shares_friend_system_id
  ON public.system_friend_member_shares (friend_system_id);
--> statement-breakpoint
-- Release gate marker. Production builds assert this exact value before Next.js builds.
INSERT INTO public.app_settings (key, value, updated_at)
VALUES ('schema_version', '20260913_03', now())
ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = EXCLUDED.updated_at;
