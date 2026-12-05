DELETE FROM role_permissions WHERE permission = 'booking.see_sizes';

DELETE FROM notifications_templates WHERE topic = 'insights.weekly_summary';

DROP TABLE insights_summary_subscribers;

CREATE OR REPLACE FUNCTION insights_src_signins(since timestamptz)
RETURNS TABLE (user_id uuid, at timestamptz)
LANGUAGE plpgsql STABLE AS $$
#variable_conflict use_column
BEGIN
    RETURN QUERY SELECT sessions.user_id, sessions.created_at FROM sessions WHERE sessions.created_at >= since;
END $$;

DROP TABLE auth_sign_ins;
