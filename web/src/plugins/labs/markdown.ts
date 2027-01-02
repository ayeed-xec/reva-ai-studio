export type MarkdownBlock =
  | { kind: 'heading'; level: number; text: string }
  | { kind: 'paragraph'; text: string }
  | { kind: 'bullets'; items: string[] }
  | { kind: 'numbers'; items: string[]; start: number }
  | { kind: 'quote'; text: string }
  | { kind: 'table'; header: string[]; rows: string[][] }
  | { kind: 'code'; text: string };

export type InlinePiece =
  | { kind: 'text'; text: string }
  | { kind: 'code'; text: string }
  | { kind: 'strong'; pieces: InlinePiece[] }
  | { kind: 'em'; pieces: InlinePiece[] }
  | { kind: 'link'; text: string; href: string };

const fencePattern = /^\s{0,3}(`{3,}|~{3,})/;
const headingPattern = /^\s{0,3}(#{1,6})\s+(.*?)(?:\s+#+)?\s*$/;
const bulletPattern = /^\s*[-*+]\s+(.*)$/;
const numberPattern = /^\s*(\d{1,9})[.)]\s+(.*)$/;

const quotePattern = /^\s{0,3}>\s?(.*)$/;
const tableRulePattern = /^\s*\|?\s*:?-+:?\s*(\|\s*:?-+:?\s*)*\|?\s*$/;

function startsTable(lines: readonly string[], index: number) {
  const rule = lines[index + 1] ?? '';
  return (lines[index] ?? '').includes('|') && rule.includes('|') && tableRulePattern.test(rule);
}

function rowCells(line: string) {
  return line
    .trim()
    .replace(/^\|/, '')
    .replace(/\|$/, '')
    .split('|')
    .map((cell) => cell.trim());
}

function startsBlock(line: string) {
  return quotePattern.test(line) || fencePattern.test(line) || headingPattern.test(line) || bulletPattern.test(line) || numberPattern.test(line);
}

function listItems(lines: readonly string[], from: number, pattern: RegExp, group: number) {
  const items: string[] = [];
  let index = from;
  while (index < lines.length) {
    const line = lines[index] ?? '';
    const item = pattern.exec(line);
    if (item !== null) {
      items.push(item[group] ?? '');
    } else if (line.trim() !== '' && /^\s+/.test(line) && items.length > 0) {
      items[items.length - 1] = `${items[items.length - 1] ?? ''} ${line.trim()}`;
    } else {
      break;
    }
    index += 1;
  }
  return { items, next: index };
}

export function markdownBlocks(source: string): MarkdownBlock[] {
  const lines = source.replace(/\r\n?/g, '\n').split('\n');
  const blocks: MarkdownBlock[] = [];
  let index = 0;
  while (index < lines.length) {
    const line = lines[index] ?? '';
    const fence = fencePattern.exec(line);
    if (fence !== null) {
      const marker = fence[1] ?? '```';
      const body: string[] = [];
      index += 1;
      while (index < lines.length && !(lines[index] ?? '').trim().startsWith(marker)) {
        body.push(lines[index] ?? '');
        index += 1;
      }
      index += 1;
      blocks.push({ kind: 'code', text: body.join('\n') });
      continue;
    }
    if (line.trim() === '') {
      index += 1;
      continue;
    }
    const heading = headingPattern.exec(line);
    if (heading !== null) {
      blocks.push({ kind: 'heading', level: (heading[1] ?? '#').length, text: heading[2] ?? '' });
      index += 1;
      continue;
    }
    if (bulletPattern.test(line)) {
      const { items, next } = listItems(lines, index, bulletPattern, 1);
      blocks.push({ kind: 'bullets', items });
      index = next;
      continue;
    }
    const numbered = numberPattern.exec(line);
    if (numbered !== null) {
      const { items, next } = listItems(lines, index, numberPattern, 2);
      blocks.push({ kind: 'numbers', items, start: Number(numbered[1] ?? '1') });
      index = next;
      continue;
    }
    const quote: string[] = [];
    for (let match = quotePattern.exec(line); match !== null; match = quotePattern.exec(lines[index] ?? '')) {
      quote.push((match[1] ?? '').trim());
      index += 1;
    }
    if (quote.length > 0) {
      blocks.push({ kind: 'quote', text: quote.join(' ').trim() });
      continue;
    }
    if (startsTable(lines, index)) {
      const rows: string[][] = [];
      index += 2;
      while ((lines[index] ?? '').includes('|')) {
        rows.push(rowCells(lines[index] ?? ''));
        index += 1;
      }
      blocks.push({ kind: 'table', header: rowCells(line), rows });
      continue;
    }
    const paragraph: string[] = [];
    while (
      index < lines.length &&
      (lines[index] ?? '').trim() !== '' &&
      !startsBlock(lines[index] ?? '') &&
      !startsTable(lines, index)
    ) {
      paragraph.push((lines[index] ?? '').trim());
      index += 1;
    }
    blocks.push({ kind: 'paragraph', text: paragraph.join(' ') });
  }
  return blocks;
}

const inlinePattern =
  /`([^`]+)`|\*\*(.+?)\*\*|(?<![\w])__(.+?)__(?![\w])|\*([^*\s](?:[^*]*[^*\s])?)\*|(?<![\w])_([^_\s](?:[^_]*[^_\s])?)_(?![\w])|\[([^\]]+)\]\(([^)\s]+)\)/g;

function safeHref(href: string) {
  return /^https?:\/\//i.test(href) ? href : null;
}

export function inlinePieces(text: string): InlinePiece[] {
  const pieces: InlinePiece[] = [];
  let last = 0;
  for (const match of text.matchAll(inlinePattern)) {
    const at = match.index;
    if (at > last) {
      pieces.push({ kind: 'text', text: text.slice(last, at) });
    }
    const [whole, code, strong, strongUnderscore, em, emUnderscore, linkText, href] = match;
    if (code !== undefined) {
      pieces.push({ kind: 'code', text: code });
    } else if (strong !== undefined || strongUnderscore !== undefined) {
      pieces.push({ kind: 'strong', pieces: inlinePieces(strong ?? strongUnderscore ?? '') });
    } else if (em !== undefined || emUnderscore !== undefined) {
      pieces.push({ kind: 'em', pieces: inlinePieces(em ?? emUnderscore ?? '') });
    } else if (linkText !== undefined && href !== undefined) {
      const safe = safeHref(href);
      pieces.push(safe === null ? { kind: 'text', text: linkText } : { kind: 'link', text: linkText, href: safe });
    } else {
      pieces.push({ kind: 'text', text: whole });
    }
    last = at + whole.length;
  }
  if (last < text.length) {
    pieces.push({ kind: 'text', text: text.slice(last) });
  }
  return pieces;
}
