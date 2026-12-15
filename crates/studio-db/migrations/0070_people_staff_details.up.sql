CREATE TABLE people_staff_details (
    user_id uuid PRIMARY KEY REFERENCES users (id) ON DELETE CASCADE,
    employee_id text CHECK (employee_id ~ '^[A-Za-z0-9][A-Za-z0-9/-]{0,31}$'),
    department text CHECK (department IS NULL OR (btrim(department) = department AND char_length(department) BETWEEN 1 AND 100)),
    phone text CHECK (phone ~ '^\+?[0-9][0-9 -]{5,19}$'),
    updated_at timestamptz NOT NULL,
    updated_by uuid NOT NULL REFERENCES users (id)
);
