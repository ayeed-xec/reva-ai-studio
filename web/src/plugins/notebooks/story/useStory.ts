import { useCallback, useEffect, useRef, useState } from 'react';
import { addOwn, cellsWithOwn, isOwn, isRunnable, saveDraft, sourceIn, withWork, type ControlValue, type Progress, type RunnableCell, type Story, type StoryCell } from './format';
import { KernelStopped, StoryKernel, type CellOutput, type CheckResult, type Headway, type Machine, type Usage } from './kernel';

export type PythonState = 'starting' | 'ready' | 'failed';

export interface CellRun {
  state: 'waiting' | 'running' | 'finished';
  outputs: readonly CellOutput[];
  result: CheckResult | null;
  count: number | null;
  usage: Usage | null;
  headway: Headway | null;
}

const BLANK = '____';
const OPEN_BLANK = /^[^#\n]*____/m;
const SAVE_AFTER_MS = 400;
const NOT_RUN: CellRun = { state: 'finished', outputs: [], result: null, count: null, usage: null, headway: null };
const STOPPED = 'Stopped. Run it again when you are ready.';
const NOT_RUNNING = 'Python is not running. Start it again, then run this.';
export const FILL_THE_BLANKS = `Replace each ${BLANK} with your own code, then run it again.`;

export function addOutput(outputs: readonly CellOutput[], output: CellOutput): readonly CellOutput[] {
  const last = outputs.at(-1);
  return output.kind === 'text' && last?.kind === 'text' && last.stream === output.stream
    ? [...outputs.slice(0, -1), { ...last, text: last.text + output.text }]
    : [...outputs, output];
}

function unfinishedNote(names: readonly string[]) {
  return `This step uses your work from “${names.join('” and “')}”. Finish that first, then run this again.`;
}

interface StoryOptions {
  lab: string;
  person: string;
  story: Story;
  initial: Progress;
}

export function useStory({ lab, person, story, initial }: StoryOptions) {
  const [progress, setProgress] = useState(initial);
  const [runs, setRuns] = useState<Record<string, CellRun>>({});
  const [python, setPython] = useState<PythonState>('starting');
  const [machine, setMachine] = useState<Machine | null>(null);
  const [saved, setSaved] = useState(true);
  const [session, setSession] = useState(0);
  const kernel = useRef<StoryKernel | null>(null);
  const ran = useRef(new Map<string, string>());
  const queue = useRef<Promise<unknown>>(Promise.resolve());
  const latest = useRef(initial);
  const counted = useRef(0);

  useEffect(() => {
    let live = true;
    const opened = new StoryKernel(lab, story.packages, story.compute ?? 'cpu', () => {
      if (live) {
        setPython('failed');
      }
    });
    kernel.current = opened;
    ran.current = new Map();
    counted.current = 0;
    queue.current = Promise.resolve();
    opened.ready.then(
      (opening) => {
        if (live) {
          setMachine(opening);
          setPython('ready');
        }
      },
      () => {
        if (live) {
          setPython('failed');
        }
      },
    );
    return () => {
      live = false;
      opened.close();
    };
  }, [lab, story, session]);

  useEffect(() => {
    if (progress === initial) {
      return undefined;
    }
    const timer = window.setTimeout(() => {
      setSaved(saveDraft(person, lab, progress));
    }, SAVE_AFTER_MS);
    return () => {
      window.clearTimeout(timer);
    };
  }, [progress, initial, person, lab]);

  useEffect(() => {
    const keep = () => {
      if (latest.current !== initial) {
        saveDraft(person, lab, latest.current);
      }
    };
    window.addEventListener('pagehide', keep);
    return () => {
      window.removeEventListener('pagehide', keep);
      keep();
    };
  }, [initial, person, lab]);

  const change = useCallback((next: (current: Progress) => Progress) => {
    latest.current = { ...next(latest.current), savedAt: Date.now() };
    setProgress(latest.current);
  }, []);

  const work = useCallback(
    (next: (current: Progress) => Progress) => {
      change((current) => ({ ...next(current), unsaved: true }));
    },
    [change],
  );

  const kept = useCallback(
    (sent: Progress) => {
      if (latest.current.sources === sent.sources && latest.current.own === sent.own) {
        change((current) => ({ ...current, unsaved: false }));
      }
    },
    [change],
  );

  const restore = useCallback(
    (saved: Pick<Progress, 'sources' | 'own'>) => {
      change((current) => ({ ...withWork(current, saved), unsaved: false }));
      setRuns({});
    },
    [change],
  );

  const update = useCallback((id: string, next: (current: CellRun) => CellRun) => {
    setRuns((current) => ({ ...current, [id]: next(current[id] ?? NOT_RUN) }));
  }, []);

  const runOne = useCallback(
    async (python: StoryKernel, cell: RunnableCell, code: string) => {
      if (cell.kind !== 'setup') {
        counted.current += 1;
      }
      const count = counted.current;
      update(cell.id, () => ({ state: 'running', outputs: [], result: null, count, usage: null, headway: null }));
      const ended = (error: unknown) => {
        update(cell.id, (current) => ({ ...current, state: 'finished', headway: null }));
        throw error;
      };
      const { worked, usage } = await python
        .run(
          code,
          (output) => {
            update(cell.id, (current) => ({ ...current, outputs: addOutput(current.outputs, output) }));
          },
          (headway) => {
            update(cell.id, (current) => ({ ...current, headway }));
          },
        )
        .catch(ended);
      if (worked) {
        ran.current.set(cell.id, code);
      }
      setMachine((current) => (current === null ? null : { ...current, memory: usage.memory }));
      let result: CheckResult | null = null;
      if (worked && cell.kind === 'task') {
        result = await python.check(cell.check).catch(ended);
      }
      update(cell.id, (current) => ({ ...current, state: 'finished', result, usage, headway: null }));
      if (worked && (result === null || result.passed)) {
        change((current) => ({ ...current, done: { ...current.done, [cell.id]: true } }));
      }
      return worked;
    },
    [change, update],
  );

  const catchUp = useCallback(
    async (python: StoryKernel, target: StoryCell) => {
      const unfinished: string[] = [];
      const cells = cellsWithOwn(story, latest.current);
      const upTo = cells.findIndex(({ id }) => id === target.id);
      for (const cell of cells.slice(0, Math.max(upTo, 0))) {
        if (!isRunnable(cell)) {
          continue;
        }
        const code = sourceIn(latest.current, cell);
        if (ran.current.get(cell.id) === code) {
          continue;
        }
        const worked = !OPEN_BLANK.test(code) && (await runOne(python, cell, code));
        if (!worked && cell.kind === 'task') {
          unfinished.push(cell.title);
        }
      }
      return unfinished;
    },
    [story, runOne],
  );

  const enqueue = useCallback(<Value,>(job: (python: StoryKernel) => Promise<Value>) => {
    const python = kernel.current;
    const next = queue.current.then(async () => {
      if (python === null) {
        throw new KernelStopped();
      }
      await python.ready;
      return job(python);
    });
    queue.current = next.catch(() => undefined);
    return next;
  }, []);

  const run = useCallback(
    (cell: RunnableCell) => {
      if (OPEN_BLANK.test(sourceIn(latest.current, cell))) {
        update(cell.id, () => ({ ...NOT_RUN, result: { passed: false, message: FILL_THE_BLANKS } }));
        return;
      }
      update(cell.id, (current) => ({ ...current, state: 'waiting' }));
      enqueue(async (python) => {
        const unfinished = await catchUp(python, cell);
        const worked = await runOne(python, cell, sourceIn(latest.current, cell));
        if (!worked && unfinished.length > 0) {
          update(cell.id, (current) => ({
            ...current,
            result: { passed: false, message: unfinishedNote(unfinished.slice(-1)) },
          }));
        }
      }).catch((error: unknown) => {
        const message = error instanceof KernelStopped ? STOPPED : NOT_RUNNING;
        update(cell.id, (current) => ({ ...current, state: 'finished', result: { passed: false, message }, headway: null }));
      });
    },
    [catchUp, enqueue, runOne, update],
  );

  const call = useCallback(
    (cell: StoryCell, name: string, values: Record<string, ControlValue>) =>
      enqueue(async (python) => {
        const unfinished = await catchUp(python, cell);
        try {
          return await python.call(name, values);
        } catch (error) {
          throw unfinished.length > 0 ? new Error(unfinishedNote(unfinished.slice(-1))) : error;
        }
      }),
    [catchUp, enqueue],
  );

  const edit = useCallback(
    (cell: StoryCell, source: string) => {
      work((current) => {
        if (isOwn(cell)) {
          return { ...current, own: current.own.map((own) => (own.id === cell.id ? { ...own, source } : own)) };
        }
        const sources = { ...current.sources };
        if (source === cell.source) {
          Reflect.deleteProperty(sources, cell.id);
        } else {
          sources[cell.id] = source;
        }
        return { ...current, sources };
      });
    },
    [work],
  );

  const add = useCallback(
    (after: string) => {
      const id = `own-${Date.now().toString(36)}-${String(latest.current.own.length)}`;
      work((current) => ({ ...current, own: addOwn(current.own, after, id) }));
      return id;
    },
    [work],
  );

  const remove = useCallback(
    (id: string) => {
      work((current) => ({ ...current, own: current.own.filter((own) => own.id !== id) }));
    },
    [work],
  );

  const answer = useCallback(
    (cell: StoryCell, option: number) => {
      change((current) => ({ ...current, answers: { ...current.answers, [cell.id]: option } }));
    },
    [change],
  );

  const goTo = useCallback(
    (chapter: string | null) => {
      change((current) => ({ ...current, chapter }));
    },
    [change],
  );

  const restart = useCallback(() => {
    setPython('starting');
    setSession((current) => current + 1);
  }, []);

  return { progress, runs, python, machine, saved, latest, run, call, edit, add, remove, answer, goTo, restart, kept, restore };
}

export type StoryState = ReturnType<typeof useStory>;
