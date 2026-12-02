CREATE EXTENSION IF NOT EXISTS btree_gist;

CREATE TYPE booking_pool AS ENUM ('student', 'researcher');

CREATE TYPE booking_state AS ENUM (
    'standby',
    'confirmed',
    'active',
    'completed',
    'released',
    'cancelled',
    'reclaimed'
);

CREATE TYPE booking_drift_kind AS ENUM ('unadvertised_slices', 'unbooked_workload');

CREATE TABLE booking_slices (
    id text PRIMARY KEY CHECK (id ~ '^[A-Z][A-Z0-9]{0,15}$'),
    node text NOT NULL CHECK (node <> ''),
    gpu_index integer NOT NULL CHECK (gpu_index >= 0),
    mig_instance integer CHECK (mig_instance >= 0),
    size_gb integer NOT NULL CHECK (size_gb > 0),
    pool booking_pool NOT NULL,
    resource text NOT NULL CHECK (resource <> ''),
    purpose text NOT NULL CHECK (purpose <> ''),
    bookable boolean NOT NULL,
    in_service boolean NOT NULL,
    created_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL
);

CREATE TABLE booking_bookings (
    id uuid PRIMARY KEY,
    user_id uuid NOT NULL REFERENCES users (id),
    pool booking_pool NOT NULL,
    state booking_state NOT NULL,
    slice_id text REFERENCES booking_slices (id),
    starts_at timestamptz,
    ends_at timestamptz,
    checked_in_at timestamptz,
    session_started_at timestamptz,
    ended_at timestamptz,
    minutes_held integer CHECK (minutes_held >= 0),
    charged_at timestamptz,
    created_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL,
    CONSTRAINT booking_bookings_slot_is_whole CHECK (
        (slice_id IS NULL) = (starts_at IS NULL) AND (starts_at IS NULL) = (ends_at IS NULL)
    ),
    CONSTRAINT booking_bookings_slot_ends_after_start CHECK (ends_at > starts_at),
    CONSTRAINT booking_bookings_held_has_slot CHECK (
        slice_id IS NOT NULL OR state IN ('standby', 'cancelled')
    ),
    CONSTRAINT booking_bookings_minutes_when_ended CHECK (
        (state IN ('completed', 'reclaimed')) = (minutes_held IS NOT NULL)
    ),
    CONSTRAINT booking_bookings_one_booking_per_slot EXCLUDE USING gist (
        slice_id WITH =,
        tstzrange(starts_at, ends_at) WITH &&
    ) WHERE (state IN ('confirmed', 'active'))
);

CREATE UNIQUE INDEX booking_bookings_one_waiting_per_person
    ON booking_bookings (user_id) WHERE state IN ('standby', 'confirmed');
CREATE INDEX booking_bookings_live
    ON booking_bookings (pool, state) WHERE state IN ('standby', 'confirmed', 'active');
CREATE INDEX booking_bookings_holder ON booking_bookings (user_id, created_at);
CREATE INDEX booking_bookings_slot_start ON booking_bookings (starts_at);
CREATE INDEX booking_bookings_uncharged
    ON booking_bookings (ended_at) WHERE charged_at IS NULL AND state IN ('completed', 'reclaimed');

CREATE TABLE booking_transitions (
    id uuid PRIMARY KEY,
    booking_id uuid NOT NULL REFERENCES booking_bookings (id),
    from_state booking_state,
    to_state booking_state NOT NULL,
    actor_id uuid REFERENCES users (id),
    at timestamptz NOT NULL,
    created_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL
);

CREATE INDEX booking_transitions_booking ON booking_transitions (booking_id, at);

CREATE TABLE booking_drift (
    key text PRIMARY KEY,
    kind booking_drift_kind NOT NULL,
    detail text NOT NULL,
    slice_ids text[] NOT NULL,
    first_seen_at timestamptz NOT NULL,
    last_seen_at timestamptz NOT NULL,
    created_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL
);

CREATE TABLE booking_reconciliations (
    id uuid PRIMARY KEY,
    ran_at timestamptz NOT NULL,
    drift_count integer NOT NULL CHECK (drift_count >= 0),
    created_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL
);

CREATE INDEX booking_reconciliations_ran_at ON booking_reconciliations (ran_at);
