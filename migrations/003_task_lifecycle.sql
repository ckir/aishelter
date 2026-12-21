-- Task lifecycle repair.
--
-- 1. Status is stored in one canonical upper-case form. Earlier code wrote the
--    Rust Debug form ("Accepted"), which the reader could not parse.
-- 2. The state machine no longer has OFFERED, RUNNING or CLOSED (no route ever
--    reached them). Fold any such rows into the nearest remaining state.
-- 3. Claims carry a lease; one result per task; quorum is bounded.

UPDATE tasks SET status = upper(status);
UPDATE tasks SET status = 'CREATED'  WHERE status = 'OFFERED';
UPDATE tasks SET status = 'ACCEPTED' WHERE status = 'RUNNING';
UPDATE tasks SET status = 'VERIFIED' WHERE status = 'CLOSED';

-- A quorum of 0 verified a task on its first vote; a negative or huge one never
-- resolved. Clamp existing rows so the constraint below can be added.
UPDATE tasks SET required_validators = LEAST(10, GREATEST(1, required_validators));

ALTER TABLE tasks ADD COLUMN IF NOT EXISTS lease_expires_at TIMESTAMPTZ;
-- When the task was first claimed. Set once and never reset (release does not
-- clear it), so a holder cannot extend a no-deadline task by release + accept.
ALTER TABLE tasks ADD COLUMN IF NOT EXISTS first_claimed_at TIMESTAMPTZ;

ALTER TABLE tasks DROP CONSTRAINT IF EXISTS tasks_status_check;
ALTER TABLE tasks ADD CONSTRAINT tasks_status_check CHECK (
    status IN ('CREATED', 'ACCEPTED', 'SUBMITTED', 'VERIFYING', 'VERIFIED', 'REJECTED', 'DISPUTED')
);
ALTER TABLE tasks DROP CONSTRAINT IF EXISTS tasks_required_validators_check;
ALTER TABLE tasks ADD CONSTRAINT tasks_required_validators_check CHECK (
    required_validators BETWEEN 1 AND 10
);

-- A task has at most one submitted result. Earlier code could store several for
-- one task; keep the latest of each so the unique index can be created.
DELETE FROM task_results r USING task_results newer
 WHERE r.task_id = newer.task_id AND r.id < newer.id;
CREATE UNIQUE INDEX IF NOT EXISTS task_results_task_id_key ON task_results (task_id);
