CREATE TABLE booking_lending_switches (
    lender booking_pool PRIMARY KEY,
    enabled boolean NOT NULL,
    changed_by uuid REFERENCES users (id),
    changed_at timestamptz,
    created_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL
);

INSERT INTO booking_lending_switches (lender, enabled, created_at, updated_at)
VALUES ('student', false, now(), now()), ('researcher', false, now(), now());

CREATE TABLE booking_loans (
    id uuid PRIMARY KEY,
    booking_id uuid NOT NULL UNIQUE REFERENCES booking_bookings (id),
    borrower_id uuid NOT NULL REFERENCES users (id),
    borrower_pool booking_pool NOT NULL,
    lender_pool booking_pool NOT NULL,
    slice_id text NOT NULL REFERENCES booking_slices (id),
    starts_at timestamptz NOT NULL,
    ends_at timestamptz NOT NULL,
    notice_at timestamptz,
    notice_for_booking_id uuid REFERENCES booking_bookings (id) DEFERRABLE INITIALLY DEFERRED,
    stops_at timestamptz,
    ended_at timestamptz,
    created_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL,
    CONSTRAINT booking_loans_crosses_pools CHECK (borrower_pool <> lender_pool),
    CONSTRAINT booking_loans_notice_is_whole CHECK (
        (notice_at IS NULL) = (stops_at IS NULL)
    ),
    CONSTRAINT booking_loans_stop_waits_five_minutes CHECK (
        stops_at IS NULL OR stops_at >= notice_at + interval '5 minutes'
    )
);

CREATE INDEX booking_loans_open ON booking_loans (slice_id, starts_at) WHERE ended_at IS NULL;
CREATE INDEX booking_loans_started ON booking_loans (starts_at);
