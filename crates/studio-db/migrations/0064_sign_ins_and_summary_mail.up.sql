CREATE TABLE auth_sign_ins (
    user_id uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    signed_in_at timestamptz NOT NULL
);

CREATE INDEX auth_sign_ins_by_time ON auth_sign_ins (signed_in_at);

INSERT INTO auth_sign_ins (user_id, signed_in_at)
SELECT sessions.user_id, sessions.created_at FROM sessions;

CREATE OR REPLACE FUNCTION insights_src_signins(since timestamptz)
RETURNS TABLE (user_id uuid, at timestamptz)
LANGUAGE plpgsql STABLE AS $$
#variable_conflict use_column
BEGIN
    RETURN QUERY SELECT auth_sign_ins.user_id, auth_sign_ins.signed_in_at FROM auth_sign_ins
    WHERE auth_sign_ins.signed_in_at >= since;
END $$;

CREATE TABLE insights_summary_subscribers (
    user_id uuid PRIMARY KEY REFERENCES users (id) ON DELETE CASCADE,
    subscribed_at timestamptz NOT NULL
);

INSERT INTO notifications_templates (id, topic, subject, body, created_at, updated_at)
VALUES (gen_random_uuid(), 'insights.weekly_summary', 'REVA AI Studio weekly summary: week of {{week}}',
        E'{{summary}}\n\nOpen Insights in REVA AI Studio to see the figures behind this summary. To stop these emails, turn off Email me each weekly summary on the Weekly summary tab.', now(), now())
ON CONFLICT (topic) DO NOTHING;

INSERT INTO role_permissions (role_id, permission)
SELECT id, 'booking.see_sizes' FROM roles WHERE key IN ('admin', 'faculty', 'researcher', 'student')
ON CONFLICT DO NOTHING;
