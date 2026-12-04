CREATE TABLE booking_aidaptiv (
    booking_id uuid PRIMARY KEY REFERENCES booking_bookings (id) ON DELETE CASCADE,
    rancher_user_id text NOT NULL CHECK (rancher_user_id <> ''),
    cluster_username text NOT NULL CHECK (cluster_username <> ''),
    pod_name text NOT NULL CHECK (pod_name <> ''),
    offload_claim text,
    started_at timestamptz,
    stopped_at timestamptz,
    problem text,
    created_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL
);

CREATE INDEX booking_aidaptiv_running_idx ON booking_aidaptiv (booking_id)
    WHERE started_at IS NOT NULL AND stopped_at IS NULL;
