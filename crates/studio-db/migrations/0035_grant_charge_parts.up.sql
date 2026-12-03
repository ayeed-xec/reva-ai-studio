CREATE TABLE people_compute_charge_parts (
    booking_id uuid NOT NULL REFERENCES people_compute_charges (booking_id) ON DELETE CASCADE,
    request_id uuid NOT NULL REFERENCES people_compute_requests (id) ON DELETE CASCADE,
    minutes integer NOT NULL CHECK (minutes > 0),
    PRIMARY KEY (booking_id, request_id)
);

CREATE INDEX people_compute_charge_parts_request_idx ON people_compute_charge_parts (request_id);

DO $$
DECLARE
    charge record;
    open_grant record;
    left_over integer;
    taken integer;
BEGIN
    FOR charge IN
        SELECT booking_id, student_id, minutes, created_at
          FROM people_compute_charges
         ORDER BY created_at, booking_id
    LOOP
        left_over := charge.minutes;
        FOR open_grant IN
            SELECT requests.id,
                   requests.granted_minutes - COALESCE(
                       (SELECT sum(parts.minutes) FROM people_compute_charge_parts parts
                         WHERE parts.request_id = requests.id), 0) AS free
              FROM people_compute_requests requests
             WHERE requests.student_id = charge.student_id
               AND requests.status = 'approved'
               AND requests.decided_at <= charge.created_at
               AND requests.expires_at > charge.created_at
             ORDER BY requests.expires_at, requests.id
        LOOP
            EXIT WHEN left_over <= 0;
            taken := LEAST(left_over, open_grant.free);
            IF taken > 0 THEN
                INSERT INTO people_compute_charge_parts (booking_id, request_id, minutes)
                VALUES (charge.booking_id, open_grant.id, taken);
                left_over := left_over - taken;
            END IF;
        END LOOP;
    END LOOP;
END $$;
