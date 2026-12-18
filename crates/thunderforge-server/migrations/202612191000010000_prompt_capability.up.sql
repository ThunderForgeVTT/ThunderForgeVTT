-- Spec 116: whether a generator's model honours a "leave out" (negative)
-- description. NULL: the worker did not say (it predates spec 116, or its
-- workflow states nothing).
ALTER TABLE local_ai_keys
    ADD COLUMN reported_negative_prompt TEXT
        CHECK (reported_negative_prompt IN ('honoured', 'ignored'));

-- The capability of the model expected to make the picture (at admission)
-- and then of the one that took it (at claim). With `negative_prompt`, it
-- says whether the "leave out" text was used. NULL on older rows: not
-- recorded.
ALTER TABLE image_generation_jobs
    ADD COLUMN negative_prompt_support TEXT
        CHECK (negative_prompt_support IN ('honoured', 'ignored'));
