import { Fragment, type ReactNode } from 'react';
import type { LibraryCell, LibraryNotebook } from './libraryApi';
import { inlinePieces, markdownBlocks, type InlinePiece, type MarkdownBlock } from './markdown';

function Inline({ pieces }: { pieces: readonly InlinePiece[] }) {
  return (
    <>
      {pieces.map((piece, index) => {
        const key = String(index);
        switch (piece.kind) {
          case 'text':
            return <Fragment key={key}>{piece.text}</Fragment>;
          case 'code':
            return (
              <code key={key} className="rounded-box bg-side px-1 font-mono">
                {piece.text}
              </code>
            );
          case 'strong':
            return (
              <strong key={key}>
                <Inline pieces={piece.pieces} />
              </strong>
            );
          case 'em':
            return (
              <em key={key}>
                <Inline pieces={piece.pieces} />
              </em>
            );
          case 'link':
            return (
              <a key={key} href={piece.href} target="_blank" rel="noreferrer" className="text-action underline">
                {piece.text}
              </a>
            );
        }
      })}
    </>
  );
}

function Text({ text }: { text: string }) {
  return <Inline pieces={inlinePieces(text)} />;
}

function Heading({ level, children }: { level: number; children: ReactNode }) {
  if (level <= 1) {
    return <h3 className="text-base font-semibold text-ink">{children}</h3>;
  }
  if (level === 2) {
    return <h4 className="text-sm font-semibold text-ink">{children}</h4>;
  }
  if (level === 3) {
    return <h5 className="text-sm font-semibold text-ink">{children}</h5>;
  }
  return <h6 className="text-sm font-medium text-ink">{children}</h6>;
}

function Block({ block }: { block: MarkdownBlock }) {
  switch (block.kind) {
    case 'heading':
      return (
        <Heading level={block.level}>
          <Text text={block.text} />
        </Heading>
      );
    case 'paragraph':
      return (
        <p>
          <Text text={block.text} />
        </p>
      );
    case 'bullets':
      return (
        <ul className="list-disc pl-5">
          {block.items.map((item, index) => (
            <li key={String(index)}>
              <Text text={item} />
            </li>
          ))}
        </ul>
      );
    case 'numbers':
      return (
        <ol start={block.start} className="list-decimal pl-5">
          {block.items.map((item, index) => (
            <li key={String(index)}>
              <Text text={item} />
            </li>
          ))}
        </ol>
      );
    case 'quote':
      return (
        <blockquote className="border-l-2 border-line-strong pl-4 text-ink">
          <Text text={block.text} />
        </blockquote>
      );
    case 'table':
      return (
        <div className="overflow-x-auto">
          <table className="text-left text-sm">
            <thead>
              <tr>
                {block.header.map((cell, index) => (
                  <th key={String(index)} scope="col" className="py-1.5 pr-6 font-normal text-muted">
                    <Text text={cell} />
                  </th>
                ))}
              </tr>
            </thead>
            <tbody>
              {block.rows.map((row, index) => (
                <tr key={String(index)} className="border-t border-line align-top">
                  {row.map((cell, at) => (
                    <td key={String(at)} className="py-1.5 pr-6">
                      <Text text={cell} />
                    </td>
                  ))}
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      );
    case 'code':
      return (
        <pre className="overflow-x-auto rounded-box bg-side p-3 font-mono text-xs">
          <code>{block.text}</code>
        </pre>
      );
  }
}

export function Markdown({ source }: { source: string }) {
  return (
    <div className="flex max-w-[72ch] flex-col gap-3 text-base text-text">
      {markdownBlocks(source).map((block, index) => (
        <Block key={String(index)} block={block} />
      ))}
    </div>
  );
}

function SourceBlock({ label, source }: { label: string; source: string }) {
  return (
    <figure className="m-0 flex flex-col gap-1">
      <figcaption className="text-xs text-muted">{label}</figcaption>
      <pre className="overflow-x-auto rounded-box bg-side p-4 font-mono text-xs text-text">
        <code>{source}</code>
      </pre>
    </figure>
  );
}

function Cell({ cell }: { cell: LibraryCell }) {
  switch (cell.kind) {
    case 'markdown':
      return <Markdown source={cell.source} />;
    case 'code':
      return <SourceBlock label="Code" source={cell.source} />;
    case 'raw':
      return <SourceBlock label="Plain text" source={cell.source} />;
  }
}

export function NotebookPreview({ notebook }: { notebook: LibraryNotebook }) {
  if (notebook.cells.length === 0) {
    return <p className="text-sm text-muted">The starter notebook has no cells yet.</p>;
  }
  return (
    <ol aria-label="Starter notebook" className="flex flex-col gap-4">
      {notebook.cells.map((cell, index) => (
        <li key={String(index)} className="min-w-0">
          <Cell cell={cell} />
        </li>
      ))}
    </ol>
  );
}
