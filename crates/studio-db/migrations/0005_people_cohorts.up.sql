CREATE TABLE people_cohorts (
    id uuid PRIMARY KEY,
    name text NOT NULL UNIQUE CHECK (name <> ''),
    programme text NOT NULL CHECK (programme <> ''),
    year_of_study smallint NOT NULL CHECK (year_of_study BETWEEN 1 AND 5),
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE people_enrolments (
    id uuid PRIMARY KEY,
    cohort_id uuid NOT NULL REFERENCES people_cohorts (id) ON DELETE CASCADE,
    roll_number text NOT NULL CHECK (roll_number <> ''),
    display_name text NOT NULL CHECK (display_name <> ''),
    email text NOT NULL CHECK (email <> ''),
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (cohort_id, roll_number),
    CONSTRAINT people_enrolments_cohort_email_key UNIQUE (cohort_id, email) DEFERRABLE INITIALLY DEFERRED
);

CREATE INDEX people_enrolments_email_idx ON people_enrolments (email);

CREATE TABLE people_cohort_faculty (
    cohort_id uuid NOT NULL REFERENCES people_cohorts (id) ON DELETE CASCADE,
    faculty_id uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (cohort_id, faculty_id)
);

CREATE INDEX people_cohort_faculty_faculty_id_idx ON people_cohort_faculty (faculty_id);
