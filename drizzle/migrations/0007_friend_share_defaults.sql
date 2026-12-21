-- NULL retains full sharing for members without an individual rule.
ALTER TABLE public.system_friendships
  ADD COLUMN IF NOT EXISTS default_share_a text,
  ADD COLUMN IF NOT EXISTS default_share_b text;
