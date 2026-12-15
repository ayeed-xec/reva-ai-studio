CREATE EXTENSION IF NOT EXISTS btree_gist;

CREATE TYPE labs_device AS ENUM ('cpu', 'gpu');
CREATE TYPE labs_ai_help AS ENUM ('full', 'hints', 'off');

CREATE TABLE labs_experiments (
    id uuid PRIMARY KEY,
    lab_id uuid NOT NULL,
    lab_version integer NOT NULL,
    position integer NOT NULL CHECK (position >= 0),
    title text NOT NULL CHECK (title <> ''),
    aim text NOT NULL DEFAULT '',
    instructions text NOT NULL DEFAULT '',
    required_names jsonb NOT NULL DEFAULT '[]' CHECK (jsonb_typeof(required_names) = 'array'),
    device labs_device NOT NULL,
    minutes integer NOT NULL CHECK (minutes > 0),
    dataset_id text,
    marks integer NOT NULL DEFAULT 0 CHECK (marks >= 0),
    ai_help labs_ai_help NOT NULL DEFAULT 'full',
    solution_key text,
    checks_key text,
    measured_seconds integer CHECK (measured_seconds >= 0),
    measured_memory_mb integer CHECK (measured_memory_mb >= 0),
    measured_at timestamptz,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    FOREIGN KEY (lab_id, lab_version) REFERENCES labs_versions (lab_id, number) ON DELETE CASCADE,
    UNIQUE (lab_id, lab_version, position),
    CHECK ((measured_at IS NULL) = (measured_seconds IS NULL))
);

CREATE TYPE planner_gpu_role AS ENUM ('student_lab', 'research', 'ai_answers');

CREATE TABLE planner_gpus (
    id text PRIMARY KEY CHECK (id ~ '^[a-z0-9][a-z0-9-]{0,31}$'),
    node text NOT NULL CHECK (node <> ''),
    gpu_index integer NOT NULL CHECK (gpu_index >= 0),
    memory_gb integer NOT NULL CHECK (memory_gb > 0),
    role planner_gpu_role NOT NULL,
    in_service boolean NOT NULL DEFAULT true,
    updated_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (node, gpu_index)
);

CREATE TABLE planner_shares (
    id text PRIMARY KEY CHECK (id ~ '^[a-z0-9][a-z0-9-]{0,47}$'),
    gpu_id text NOT NULL REFERENCES planner_gpus (id),
    share_index integer NOT NULL CHECK (share_index >= 0),
    memory_gb integer NOT NULL CHECK (memory_gb > 0),
    UNIQUE (gpu_id, share_index)
);

CREATE TYPE planner_approval_mode AS ENUM ('automatic', 'manual');

CREATE TABLE planner_approval_rules (
    role_key text PRIMARY KEY CHECK (role_key <> ''),
    mode planner_approval_mode NOT NULL,
    threshold_percent integer NOT NULL DEFAULT 85 CHECK (threshold_percent BETWEEN 1 AND 100),
    updated_at timestamptz NOT NULL DEFAULT now()
);

INSERT INTO planner_approval_rules (role_key, mode) VALUES
    ('admin', 'automatic'),
    ('faculty', 'automatic'),
    ('student', 'automatic')
ON CONFLICT DO NOTHING;

CREATE TYPE planner_kind AS ENUM ('lab', 'catch_up', 'practice', 'personal', 'block');
CREATE TYPE planner_state AS ENUM ('requested', 'confirmed', 'declined', 'cancelled', 'finished');

CREATE TABLE planner_reservations (
    id uuid PRIMARY KEY,
    kind planner_kind NOT NULL,
    priority smallint GENERATED ALWAYS AS (
        CASE kind
            WHEN 'block' THEN 0
            WHEN 'lab' THEN 1
            WHEN 'catch_up' THEN 2
            WHEN 'practice' THEN 3
            ELSE 4
        END
    ) STORED,
    state planner_state NOT NULL,
    cohort_id uuid REFERENCES people_cohorts (id),
    assignment_id uuid REFERENCES labs_assignments (id),
    user_id uuid REFERENCES users (id),
    title text NOT NULL CHECK (title <> ''),
    starts_at timestamptz NOT NULL,
    ends_at timestamptz NOT NULL,
    students integer NOT NULL DEFAULT 0 CHECK (students >= 0),
    gpu_minutes_needed integer NOT NULL DEFAULT 0 CHECK (gpu_minutes_needed >= 0),
    gpu_minutes_offered integer NOT NULL DEFAULT 0 CHECK (gpu_minutes_offered >= 0),
    slots_per_student smallint NOT NULL DEFAULT 1 CHECK (slots_per_student IN (1, 2, 4)),
    override boolean NOT NULL DEFAULT false,
    series_id uuid,
    requested_by uuid NOT NULL REFERENCES users (id),
    decided_by uuid REFERENCES users (id),
    decided_at timestamptz,
    reason text NOT NULL DEFAULT '',
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    CHECK (ends_at > starts_at),
    CHECK ((decided_at IS NULL) = (decided_by IS NULL)),
    CHECK (kind <> 'lab' OR cohort_id IS NOT NULL),
    CHECK (kind NOT IN ('practice', 'personal') OR user_id IS NOT NULL),
    CHECK (NOT override OR reason <> '')
);

CREATE INDEX planner_reservations_period_idx ON planner_reservations USING gist (tstzrange(starts_at, ends_at));
CREATE INDEX planner_reservations_cohort_idx ON planner_reservations (cohort_id, starts_at);
CREATE INDEX planner_reservations_user_idx ON planner_reservations (user_id, starts_at);
CREATE INDEX planner_reservations_series_idx ON planner_reservations (series_id) WHERE series_id IS NOT NULL;

CREATE TABLE planner_groups (
    id uuid PRIMARY KEY,
    reservation_id uuid NOT NULL REFERENCES planner_reservations (id) ON DELETE CASCADE,
    number integer NOT NULL CHECK (number > 0),
    UNIQUE (reservation_id, number),
    UNIQUE (id, reservation_id)
);

CREATE TABLE planner_group_members (
    group_id uuid NOT NULL,
    reservation_id uuid NOT NULL,
    user_id uuid NOT NULL REFERENCES users (id),
    PRIMARY KEY (group_id, user_id),
    UNIQUE (reservation_id, user_id),
    FOREIGN KEY (group_id, reservation_id) REFERENCES planner_groups (id, reservation_id) ON DELETE CASCADE
);

CREATE TYPE planner_turn_state AS ENUM ('planned', 'notified', 'active', 'finished', 'released', 'missed', 'cancelled');

CREATE TABLE planner_turns (
    id uuid PRIMARY KEY,
    reservation_id uuid NOT NULL REFERENCES planner_reservations (id) ON DELETE CASCADE,
    group_id uuid REFERENCES planner_groups (id) ON DELETE CASCADE,
    experiment_id uuid REFERENCES labs_experiments (id),
    user_id uuid REFERENCES users (id),
    share_id text NOT NULL REFERENCES planner_shares (id),
    slot smallint NOT NULL CHECK (slot BETWEEN 0 AND 3),
    starts_at timestamptz NOT NULL,
    ends_at timestamptz NOT NULL,
    state planner_turn_state NOT NULL DEFAULT 'planned',
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    CHECK (ends_at > starts_at),
    CONSTRAINT planner_turns_no_double_booking EXCLUDE USING gist (
        share_id WITH =,
        slot WITH =,
        tstzrange(starts_at, ends_at) WITH &&
    ) WHERE (state IN ('planned', 'notified', 'active'))
);

CREATE INDEX planner_turns_reservation_idx ON planner_turns (reservation_id, starts_at);
CREATE INDEX planner_turns_user_idx ON planner_turns (user_id, starts_at) WHERE user_id IS NOT NULL;

CREATE FUNCTION planner_refuse_turns_in_blocks() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF NEW.state NOT IN ('planned', 'notified', 'active') THEN
        RETURN NEW;
    END IF;
    IF TG_OP = 'UPDATE'
       AND OLD.state IN ('planned', 'notified', 'active')
       AND OLD.starts_at = NEW.starts_at
       AND OLD.ends_at = NEW.ends_at
       AND OLD.reservation_id = NEW.reservation_id THEN
        RETURN NEW;
    END IF;
    PERFORM pg_advisory_xact_lock(hashtext('planner_calendar'));
    IF EXISTS (
        SELECT 1 FROM planner_reservations block
        JOIN planner_reservations own ON own.id = NEW.reservation_id
        WHERE block.kind = 'block'
          AND block.state = 'confirmed'
          AND NOT own.override
          AND tstzrange(block.starts_at, block.ends_at) && tstzrange(NEW.starts_at, NEW.ends_at)
    ) THEN
        RAISE EXCEPTION 'the time from % to % is blocked', NEW.starts_at, NEW.ends_at
            USING ERRCODE = 'exclusion_violation';
    END IF;
    RETURN NEW;
END;
$$;

CREATE TRIGGER planner_turns_outside_blocks
    BEFORE INSERT OR UPDATE ON planner_turns
    FOR EACH ROW EXECUTE FUNCTION planner_refuse_turns_in_blocks();

CREATE FUNCTION planner_refuse_blocks_over_turns() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF NEW.kind <> 'block' OR NEW.state <> 'confirmed' THEN
        RETURN NEW;
    END IF;
    PERFORM pg_advisory_xact_lock(hashtext('planner_calendar'));
    IF EXISTS (
        SELECT 1 FROM planner_turns turn
        JOIN planner_reservations own ON own.id = turn.reservation_id
        WHERE turn.state IN ('planned', 'notified', 'active')
          AND NOT own.override
          AND tstzrange(NEW.starts_at, NEW.ends_at) && tstzrange(turn.starts_at, turn.ends_at)
    ) THEN
        RAISE EXCEPTION 'turns are booked between % and %; move or cancel them first', NEW.starts_at, NEW.ends_at
            USING ERRCODE = 'exclusion_violation';
    END IF;
    RETURN NEW;
END;
$$;

CREATE TRIGGER planner_reservations_blocks_over_turns
    BEFORE INSERT OR UPDATE ON planner_reservations
    FOR EACH ROW EXECUTE FUNCTION planner_refuse_blocks_over_turns();

CREATE FUNCTION planner_keep_confirmed_labs() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF OLD.kind <> 'lab' OR OLD.state <> 'confirmed' THEN
        RETURN CASE WHEN TG_OP = 'DELETE' THEN OLD ELSE NEW END;
    END IF;
    IF TG_OP = 'DELETE' THEN
        RAISE EXCEPTION 'a confirmed lab is cancelled, not deleted'
            USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    IF NEW.kind <> OLD.kind THEN
        RAISE EXCEPTION 'a confirmed lab cannot change kind'
            USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    IF NEW.state IN ('confirmed', 'finished') THEN
        RETURN NEW;
    END IF;
    IF NEW.state <> 'cancelled'
       OR NEW.decided_by IS NULL
       OR NEW.reason = ''
       OR NEW.decided_at IS NOT DISTINCT FROM OLD.decided_at
       OR NEW.reason IS NOT DISTINCT FROM OLD.reason THEN
        RAISE EXCEPTION 'a confirmed lab is cancelled only by a named person with a new reason'
            USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    RETURN NEW;
END;
$$;

CREATE TRIGGER planner_reservations_keep_confirmed_labs
    BEFORE UPDATE OR DELETE ON planner_reservations
    FOR EACH ROW EXECUTE FUNCTION planner_keep_confirmed_labs();

CREATE TABLE planner_seat_events (
    id uuid PRIMARY KEY,
    turn_id uuid NOT NULL REFERENCES planner_turns (id) ON DELETE CASCADE,
    kind text NOT NULL CHECK (kind IN ('joined', 'left', 'gave_back', 'missed', 'reassigned', 'swapped', 'extended', 'memory_exceeded', 'stopped')),
    actor_id uuid REFERENCES users (id),
    detail jsonb NOT NULL DEFAULT '{}',
    at timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX planner_seat_events_turn_idx ON planner_seat_events (turn_id, at);
