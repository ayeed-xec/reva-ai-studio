ALTER TABLE booking_bookings
    ADD COLUMN session_lost_at timestamptz,
    ADD COLUMN minutes_lost integer NOT NULL DEFAULT 0 CHECK (minutes_lost >= 0),
    ADD COLUMN session_closed boolean NOT NULL DEFAULT false;
