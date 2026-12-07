-- The earlier manual 0003 hardening migration is already represented in the
-- current snapshot. Only the home-note and new-note changes are applied here.
ALTER TABLE public.systems ADD COLUMN IF NOT EXISTS pinned_note_id text;
--> statement-breakpoint
DO $$
BEGIN
  IF NOT EXISTS (
    SELECT 1 FROM pg_constraint
    WHERE conrelid = 'public.systems'::regclass
      AND conname = 'systems_pinned_note_id_system_notes_id_fk'
  ) THEN
    ALTER TABLE public.systems ADD CONSTRAINT systems_pinned_note_id_system_notes_id_fk
      FOREIGN KEY (pinned_note_id) REFERENCES public.system_notes(id) ON DELETE SET NULL;
  END IF;
END $$;
--> statement-breakpoint
ALTER TABLE public.system_notes ALTER COLUMN is_private SET DEFAULT 1;
