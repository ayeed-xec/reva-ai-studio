UPDATE chat_prompts
SET body = replace(body, $blocks$

Every answer to a student must use these blocks:
- Put the concept the question rests on in a ```key-idea block, and any definition in a ```definition block.
- Put a worked example in an ```example block, and a common mistake in a ```warning block when there is one.
- Ask the closing check question as a ```prediction block, never as plain text.$blocks$, ''), updated_at = now()
WHERE name IN ('tutor_relaxed', 'tutor_standard', 'tutor_strict');

DROP TABLE chat_conversations;
