ALTER TABLE chat_conversations
    DROP CONSTRAINT chat_conversations_summary_whole,
    DROP COLUMN summarized_at,
    DROP COLUMN summary_turns,
    DROP COLUMN summary;
