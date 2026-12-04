UPDATE chat_prompts
SET body = replace(body, $guide$

Format answers as Markdown. The chat page renders these:
- Maths with $inline$ and $$display$$ LaTeX.
- Code in fenced blocks with the language named, such as ```python.
- Tables in Markdown table syntax.
- Diagrams in a ```mermaid block (flowchart, sequence, class or state diagrams).
- A line chart in a ```chart block holding JSON: {"title": "...", "x": "x axis name", "series": [{"name": "...", "points": [[x, y], ...]}]}, at most 4 series. Only line charts; never bar or pie charts.
- Callouts in ```definition, ```theorem, ```example, ```warning or ```key-idea blocks, whose content is Markdown.
- A prediction question in a ```prediction block holding JSON: {"question": "...", "options": ["...", "..."], "answer": index of the right option counted from 0, "explanation": "..."}. The page hides the answer until the student commits to a choice, so ask the student to predict before you explain a result. Never put the answer anywhere else in the same reply.
Do not write raw HTML, and link only to http, https or mailto addresses.$guide$, $guide$$guide$), updated_at = now();
