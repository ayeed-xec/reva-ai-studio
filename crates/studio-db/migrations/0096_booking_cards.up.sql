CREATE TYPE booking_card_state AS ENUM ('serving', 'draining', 'reslicing', 'lent', 'restoring');

CREATE TYPE booking_card_size AS ENUM ('gb24', 'gb48', 'gb96');

CREATE TABLE booking_cards (
    id text PRIMARY KEY CHECK (id ~ '^[A-Z][A-Z0-9]{0,15}$'),
    state booking_card_state NOT NULL,
    layout booking_card_size,
    changed_at timestamptz NOT NULL,
    created_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL
);

CREATE TABLE booking_card_holds (
    id uuid PRIMARY KEY,
    user_id uuid NOT NULL REFERENCES users (id),
    card_id text NOT NULL REFERENCES booking_cards (id),
    size booking_card_size NOT NULL,
    lab boolean NOT NULL,
    students integer CHECK (students > 0),
    starts_at timestamptz NOT NULL,
    ends_at timestamptz NOT NULL,
    session_started_at timestamptz,
    ended_at timestamptz,
    created_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL,
    CONSTRAINT booking_card_holds_ends_after_start CHECK (ends_at > starts_at),
    CONSTRAINT booking_card_holds_lab_has_students CHECK (lab = (students IS NOT NULL))
);

CREATE INDEX booking_card_holds_open ON booking_card_holds (card_id, starts_at) WHERE ended_at IS NULL;
CREATE INDEX booking_card_holds_holder ON booking_card_holds (user_id, starts_at);

INSERT INTO role_permissions (role_id, permission)
SELECT roles.id, granted.permission
FROM (VALUES
    ('researcher', 'booking.book_card'),
    ('faculty', 'booking.book_card'),
    ('management', 'booking.book_card'),
    ('admin', 'booking.book_card'),
    ('faculty', 'booking.book_lab_card')
) AS granted (role, permission)
JOIN roles ON roles.key = granted.role
ON CONFLICT DO NOTHING;
