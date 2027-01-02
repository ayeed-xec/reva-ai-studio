export type SplitCommand = { words: string[]; problem: null } | { words: null; problem: string };

export function splitCommand(text: string): SplitCommand {
  const words: string[] = [];
  let word: string | null = null;
  let quote: string | null = null;
  for (let at = 0; at < text.length; at += 1) {
    const letter = text.charAt(at);
    const next = text.charAt(at + 1);
    if (letter === '\\' && quote !== "'" && (quote === null ? next !== '' : next === '"' || next === '\\')) {
      word = (word ?? '') + next;
      at += 1;
    } else if (quote !== null) {
      if (letter === quote) {
        quote = null;
      } else {
        word = (word ?? '') + letter;
      }
    } else if (letter === '"' || letter === "'") {
      quote = letter;
      word ??= '';
    } else if (/\s/.test(letter)) {
      if (word !== null) {
        words.push(word);
        word = null;
      }
    } else {
      word = (word ?? '') + letter;
    }
  }
  if (quote !== null) {
    return { words: null, problem: `A quote is not closed. Add the missing ${quote}.` };
  }
  if (word !== null) {
    words.push(word);
  }
  return { words, problem: null };
}

export function joinCommand(words: readonly string[]): string {
  return words
    .map((word) => (/^[A-Za-z0-9_\-./=:,@%+]+$/.test(word) ? word : `'${word.replaceAll("'", `'\\''`)}'`))
    .join(' ');
}
