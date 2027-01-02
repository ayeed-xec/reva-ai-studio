import { useEffect, useId, useRef, useState, type ReactNode } from 'react';
import Markdown, { type Components, type ExtraProps } from 'react-markdown';
import rehypeHighlight from 'rehype-highlight';
import rehypeKatex from 'rehype-katex';
import remarkGfm from 'remark-gfm';
import remarkMath from 'remark-math';
import { AreaChart, type ChartTone } from '../../ui/AreaChart';
import { Button } from '../../ui/Button';
import { Icon } from '../../ui/Icon';
import { useToasts } from '../../ui/toasts';
import { savePng, saveText, standaloneSvg } from './downloads';
import { Prediction } from './Prediction';
import {
  calloutKinds,
  hasMath,
  isCallout,
  languageOf,
  parseChart,
  parsePrediction,
  plainLanguages,
  safeUrl,
  seriesCsv,
  tableCsv,
  textOf,
  type CalloutKind,
  type ChartSpec,
} from './textbook';

type HastElement = NonNullable<ExtraProps['node']>;

const tones: readonly ChartTone[] = ['brand', 'info', 'ok', 'warn'];

const calloutTone: Record<CalloutKind, string> = {
  definition: 'bg-info-bg',
  theorem: 'bg-tint',
  example: 'bg-ok-bg',
  warning: 'bg-warn-bg',
  'key-idea': 'bg-tint',
};

function SvgDownloads({ name, svg, children }: { name: string; svg: () => SVGSVGElement | null; children?: ReactNode }) {
  return (
    <div className="flex flex-wrap gap-2">
      <Button
        size="sm"
        onClick={() => {
          const element = svg();
          if (element !== null) {
            saveText(`${name}.svg`, standaloneSvg(element), 'image/svg+xml');
          }
        }}
      >
        Download SVG
      </Button>
      <Button
        size="sm"
        onClick={() => {
          const element = svg();
          if (element !== null) {
            void savePng(`${name}.png`, element);
          }
        }}
      >
        Download PNG
      </Button>
      {children}
    </div>
  );
}

function CodeBlock({ language, source, children }: { language: string; source: string; children: ReactNode }) {
  const show = useToasts((state) => state.show);
  return (
    <div className="overflow-hidden rounded-lg bg-side">
      <div className="flex items-center justify-between gap-2 pt-2 pr-2 pl-5">
        <span className="text-sm text-muted">{language === '' ? 'Code' : language}</span>
        <button
          type="button"
          aria-label="Copy the code"
          title="Copy the code"
          className="flex size-9 items-center justify-center rounded-pill text-muted hover:bg-line hover:text-ink"
          onClick={() => {
            navigator.clipboard.writeText(source).then(
              () => {
                show('Copied the code.', 'ok');
              },
              () => {
                show('Copying did not work. Select the code and copy it by hand.', 'err');
              },
            );
          }}
        >
          <Icon name="copy" size={16} />
        </button>
      </div>
      <pre className="textbook-code overflow-x-auto px-5 pt-1 pb-5 font-mono text-sm text-ink">{children}</pre>
    </div>
  );
}

function Diagram({ source }: { source: string }) {
  const id = `diagram-${useId().replaceAll(':', '')}`;
  const holder = useRef<HTMLDivElement>(null);
  const [state, setState] = useState<'drawing' | 'drawn' | 'failed'>('drawing');

  useEffect(() => {
    let live = true;
    import('mermaid')
      .then(async ({ default: mermaid }) => {
        mermaid.initialize({ startOnLoad: false, securityLevel: 'strict', theme: 'neutral' });
        const { svg } = await mermaid.render(id, source);
        const parsed = new DOMParser().parseFromString(svg, 'image/svg+xml').documentElement;
        if (live && holder.current !== null && parsed.nodeName === 'svg') {
          holder.current.replaceChildren(document.importNode(parsed, true));
          setState('drawn');
        }
      })
      .catch(() => {
        if (live) {
          setState('failed');
        }
      });
    return () => {
      live = false;
    };
  }, [id, source]);

  return (
    <figure className="flex flex-col gap-2">
      <div ref={holder} role="img" aria-label="Diagram" className="overflow-x-auto rounded-lg bg-bg p-4 shadow-cell" />
      {state === 'drawing' ? <p className="text-xs text-muted">Drawing the diagram</p> : null}
      {state === 'failed' ? (
        <>
          <p className="text-xs text-err">This diagram could not be drawn. Its source is below.</p>
          <pre className="overflow-x-auto rounded-box bg-side p-4 font-mono text-xs text-ink">{source}</pre>
        </>
      ) : null}
      {state === 'drawn' ? <SvgDownloads name="diagram" svg={() => holder.current?.querySelector('svg') ?? null} /> : null}
    </figure>
  );
}

function Chart({ spec }: { spec: ChartSpec }) {
  const holder = useRef<HTMLDivElement>(null);
  const xs = spec.series.flatMap((series) => series.points.map(([x]) => x));
  return (
    <figure className="flex flex-col gap-2">
      <figcaption className="text-xs font-semibold text-ink">{spec.title}</figcaption>
      <div ref={holder}>
        <AreaChart
          label={spec.title}
          layers={spec.series.map((series, index) => ({
            name: series.name,
            series: series.points,
            tone: tones[index % tones.length] ?? 'brand',
            format: (value) => String(Number(value.toPrecision(4))),
            fit: 'tight',
          }))}
          start={Math.min(...xs)}
          end={Math.max(...xs)}
          formatTime={(at) => `${spec.x} ${String(Number(at.toPrecision(4)))}`}
        />
      </div>
      <SvgDownloads name="chart" svg={() => holder.current?.querySelector('svg') ?? null}>
        <Button
        size="sm"
          onClick={() => {
            saveText('chart.csv', seriesCsv(spec), 'text/csv');
          }}
        >
          Download CSV
        </Button>
      </SvgDownloads>
    </figure>
  );
}

function Callout({ kind, children }: { kind: CalloutKind; children: ReactNode }) {
  return (
    <aside aria-label={calloutKinds[kind]} className={`flex flex-col gap-1 rounded-box p-5 ${calloutTone[kind]}`}>
      <p className="text-sm font-medium text-ink">{calloutKinds[kind]}</p>
      {children}
    </aside>
  );
}

function Table({ node, children }: { node: HastElement | undefined; children: ReactNode }) {
  return (
    <div className="flex flex-col items-start gap-1">
      <div className="max-w-full overflow-x-auto">
        <table className="textbook-table">{children}</table>
      </div>
      {node === undefined ? null : (
        <Button
        size="sm"
          onClick={() => {
            saveText('table.csv', tableCsv(node), 'text/csv');
          }}
        >
          Download CSV
        </Button>
      )}
    </div>
  );
}

function block(node: HastElement | undefined, children: ReactNode, complete: boolean): ReactNode {
  const code = node?.children[0];
  if (code?.type !== 'element' || code.tagName !== 'code') {
    return <pre>{children}</pre>;
  }
  const language = languageOf(code);
  const source = textOf(code).replace(/\n$/, '');
  if (isCallout(language)) {
    return (
      <Callout kind={language}>
        <Answer text={source} complete={complete} />
      </Callout>
    );
  }
  if (language === 'prediction') {
    const spec = complete ? parsePrediction(source) : undefined;
    if (spec !== undefined) {
      return <Prediction spec={spec} />;
    }
    return <p className="text-xs text-muted">{complete ? 'This prediction question could not be read.' : 'Preparing a prediction question'}</p>;
  }
  if (language === 'chart' && complete) {
    const spec = parseChart(source);
    if (spec !== undefined) {
      return <Chart spec={spec} />;
    }
  }
  if (language === 'mermaid' && complete) {
    return <Diagram source={source} />;
  }
  return (
    <CodeBlock language={language} source={source}>
      {code.children.length === 0 ? null : children}
    </CodeBlock>
  );
}

function components(complete: boolean): Components {
  return {
    pre: ({ node, children }) => block(node, children, complete),
    table: ({ node, children }) => <Table node={node}>{children}</Table>,
    a: ({ href, children }) => {
      const target = safeUrl(href ?? '');
      return target === '' ? (
        <span>{children}</span>
      ) : (
        <a href={target} target="_blank" rel="noopener noreferrer nofollow" className="text-action underline">
          {children}
        </a>
      );
    },
    img: ({ alt }) => <span className="text-muted">[image: {alt ?? 'no description'}]</span>,
  };
}

export function Answer({ text, complete }: { text: string; complete: boolean }) {
  const math = hasMath(text);
  useEffect(() => {
    if (math) {
      void import('katex/dist/katex.min.css');
    }
  }, [math]);

  return (
    <div className="textbook story flex flex-col gap-3 text-text">
      <Markdown
        skipHtml
        remarkPlugins={[remarkGfm, remarkMath]}
        rehypePlugins={[rehypeKatex, [rehypeHighlight, { plainText: plainLanguages }]]}
        urlTransform={safeUrl}
        components={components(complete)}
      >
        {text}
      </Markdown>
    </div>
  );
}
