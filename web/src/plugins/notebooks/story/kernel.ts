import type { ControlValue } from './format';
export type CellOutput =
  | { kind: 'text'; stream: 'stdout' | 'stderr'; text: string }
  | { kind: 'image'; data: string; title: string }
  | {
      kind: 'table';
      columns: readonly string[];
      index: readonly string[];
      rows: readonly (readonly string[])[];
      total_rows: number;
      total_columns: number;
    }
  | { kind: 'audio'; data: string; title: string; seconds: number; wave: readonly number[] }
  | { kind: 'error'; name: string; message: string; line: number | null; traceback: readonly string[] };

export interface Headway {
  label: string;
  part: number;
}

export interface CheckResult {
  passed: boolean;
  message: string;
}

export interface Machine {
  gpu: boolean;
  memory: number;
}

export interface Usage extends Machine {
  seconds: number;
}

type Request =
  | { type: 'start'; packages: readonly string[]; compute: 'cpu' | 'gpu' }
  | { type: 'run'; code: string }
  | { type: 'check'; code: string }
  | { type: 'call'; name: string; values: Record<string, ControlValue> };

type Reply =
  | { type: 'output'; id: number; output: CellOutput }
  | { type: 'progress'; id: number; progress: Headway }
  | { type: 'done'; id: number; value: unknown }
  | { type: 'failed'; id: number; message: string };

interface Waiting {
  resolve: (value: unknown) => void;
  reject: (error: Error) => void;
  onOutput?: (output: CellOutput) => void;
  onProgress?: (progress: Headway) => void;
}

export class KernelStopped extends Error {}

export class StoryKernel {
  private readonly worker: Worker;
  private readonly waiting = new Map<number, Waiting>();
  private issued = 0;
  private closed: Error | null = null;
  readonly ready: Promise<Machine>;

  constructor(lab: string, packages: readonly string[], compute: 'cpu' | 'gpu', onLost: () => void = () => undefined) {
    this.worker = new Worker(`/api/notebooks/lite/${lab}/story-worker.js`, { type: 'module' });
    this.worker.onmessage = ({ data }: MessageEvent<Reply>) => {
      const waiting = this.waiting.get(data.id);
      if (data.type === 'output') {
        waiting?.onOutput?.(data.output);
        return;
      }
      if (data.type === 'progress') {
        waiting?.onProgress?.(data.progress);
        return;
      }
      this.waiting.delete(data.id);
      if (data.type === 'done') {
        waiting?.resolve(data.value);
      } else {
        waiting?.reject(new Error(data.message));
      }
    };
    this.worker.onerror = () => {
      this.close(new Error('Python could not start in this browser.'));
      onLost();
    };
    this.ready = this.send({ type: 'start', packages, compute }) as Promise<Machine>;
    this.ready.catch(() => undefined);
  }

  private send(request: Request, heard: Pick<Waiting, 'onOutput' | 'onProgress'> = {}) {
    if (this.closed !== null) {
      return Promise.reject(this.closed);
    }
    this.issued += 1;
    const id = this.issued;
    return new Promise<unknown>((resolve, reject) => {
      this.waiting.set(id, { resolve, reject, ...heard });
      this.worker.postMessage({ ...request, id });
    });
  }

  async run(code: string, onOutput: (output: CellOutput) => void, onProgress: (progress: Headway) => void) {
    let worked = true;
    const usage = await this.send(
      { type: 'run', code },
      {
        onOutput: (output) => {
          worked = worked && output.kind !== 'error';
          onOutput(output);
        },
        onProgress,
      },
    );
    return { worked, usage: usage as Usage };
  }

  async check(code: string) {
    return (await this.send({ type: 'check', code })) as CheckResult;
  }

  async call(name: string, values: Record<string, ControlValue>) {
    return (await this.send({ type: 'call', name, values })) as number[];
  }

  close(reason: Error = new KernelStopped('Python was stopped.')) {
    this.closed = reason;
    this.worker.terminate();
    for (const { reject } of this.waiting.values()) {
      reject(reason);
    }
    this.waiting.clear();
  }
}
