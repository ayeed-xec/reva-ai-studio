ALTER TABLE chat_conversations
    ADD COLUMN summary text CHECK (summary IS NULL OR summary <> ''),
    ADD COLUMN summary_turns integer CHECK (summary_turns IS NULL OR summary_turns > 0),
    ADD COLUMN summarized_at timestamptz,
    ADD CONSTRAINT chat_conversations_summary_whole CHECK (
        (summary IS NULL) = (summary_turns IS NULL) AND (summary IS NULL) = (summarized_at IS NULL)
    );
