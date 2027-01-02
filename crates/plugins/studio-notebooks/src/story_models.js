const MODELS = {
  MiniLM: { task: 'feature-extraction', gpu: 'fp16', cpu: 'q8', size: [45, 23] },
  DistilBERT: { task: 'text-classification', gpu: null, cpu: 'q8', size: [67, 67] },
  DINOv2: { task: 'image-feature-extraction', gpu: 'fp16', cpu: 'q8', size: [44, 24] },
  Whisper: {
    task: 'automatic-speech-recognition',
    gpu: { encoder_model: 'fp16', decoder_model_merged: 'q8' },
    cpu: 'q8',
    size: [47, 41],
  },
  DETR: { task: 'object-detection', gpu: 'fp16', cpu: 'q8', size: [84, 43] },
  Captioner: { task: 'image-to-text', gpu: null, cpu: 'q8', size: [246, 246] },
  Granite: { task: 'text-generation', gpu: 'q4f16', cpu: null, size: [350, 350] },
};
const SAMPLE_RATE = 16_000;
const BYTES_IN_MB = 1e6;
const CACHE = 'reva-models';

const rounded = (value) => Math.round(value * 1e4) / 1e4;

const sharedCache = (base) => {
  const name = (request) => {
    const address = String(request.url ?? request);
    const at = address.indexOf('/reva/');
    return new URL(at === -1 ? address : address.slice(at), base).href;
  };
  const opened = self.caches?.open(CACHE);
  return {
    match: async (request) => (await opened)?.match(name(request)),
    put: async (request, response) => (await opened)?.put(name(request), response),
  };
};

export class Models {
  constructor(base, gpu) {
    this.base = new URL('./reva/', base).href;
    this.gpu = gpu;
    this.opened = new Map();
    this.library = null;
  }

  can(name) {
    const model = MODELS[name];
    return model !== undefined && (model.cpu !== null || this.gpu);
  }

  usesGpu(name) {
    return this.gpu && MODELS[name].gpu !== null;
  }

  async #library() {
    this.library ??= import(`${this.base}transformers.min.js`).then((library) => {
      const { env } = library;
      env.allowRemoteModels = false;
      env.allowLocalModels = true;
      env.localModelPath = `${new URL(this.base).pathname}models/`;
      env.useBrowserCache = false;
      env.useWasmCache = false;
      env.useCustomCache = self.caches !== undefined;
      env.customCache = sharedCache(self.location.origin);
      env.backends.onnx.wasm.wasmPaths = this.base;
      env.backends.onnx.wasm.numThreads = 1;
      return library;
    });
    return this.library;
  }

  async open(name, tell = () => {}) {
    if (!this.can(name)) {
      throw new Error(`${name} needs a graphics card.`);
    }
    if (!this.opened.has(name)) {
      const model = MODELS[name];
      const gpu = this.usesGpu(name);
      const whole = model.size[gpu ? 0 : 1] * BYTES_IN_MB;
      const files = new Map();
      const opening = this.#library().then(({ pipeline }) =>
        pipeline(model.task, name, {
          device: gpu ? 'webgpu' : 'wasm',
          dtype: gpu ? model.gpu : model.cpu,
          progress_callback: ({ status, file, loaded }) => {
            if (status === 'progress') {
              files.set(file, loaded);
              const ready = [...files.values()].reduce((total, part) => total + part, 0);
              tell({ label: `Loading ${name}, ${model.size[gpu ? 0 : 1]} MB`, part: Math.min(ready / whole, 1) });
            }
          },
        }),
      );
      this.opened.set(name, opening);
      opening.catch(() => this.opened.delete(name));
    }
    return this.opened.get(name);
  }

  async run(name, items, options = {}, tell = () => {}) {
    const pipe = await this.open(name, tell);
    const library = await this.#library();
    const answers = [];
    for (const [place, item] of items.entries()) {
      tell({ label: `${name} is working, ${place + 1} of ${items.length}`, part: place / items.length });
      answers.push(await this.#one(name, pipe, library, item, options));
    }
    return answers;
  }

  async #one(name, pipe, { RawImage }, item, options) {
    const picture = () => new RawImage(new Uint8ClampedArray(item.data), item.shape[1], item.shape[0], item.shape[2]);
    switch (name) {
      case 'MiniLM': {
        const answer = await pipe(item, { pooling: 'mean', normalize: true });
        return Array.from(answer.data);
      }
      case 'DistilBERT': {
        const [{ label, score }] = await pipe(item, { top_k: 1 });
        return { label: label.toLowerCase(), score: rounded(score) };
      }
      case 'DINOv2': {
        const answer = await pipe(picture());
        const [, tokens, length] = answer.dims;
        const all = answer.data;
        return Array.from(options.patches ? all.slice(length, tokens * length) : all.slice(0, length));
      }
      case 'Whisper':
        return (await pipe(new Float32Array(item.data), { sampling_rate: SAMPLE_RATE })).text.trim();
      case 'DETR':
        return (await pipe(picture(), { threshold: options.threshold ?? 0.5 })).map(({ label, score, box }) => ({
          label,
          score: rounded(score),
          box: [box.xmin, box.ymin, box.xmax, box.ymax].map(Math.round),
        }));
      case 'Captioner':
        return (await pipe(picture(), { max_new_tokens: options.max_tokens ?? 24 }))[0].generated_text.trim();
      default: {
        const messages = typeof item === 'string' ? [{ role: 'user', content: item }] : item;
        const warm = (options.temperature ?? 0) > 0;
        const answer = await pipe(messages, {
          max_new_tokens: options.max_tokens ?? 64,
          do_sample: warm,
          ...(warm ? { temperature: options.temperature, top_k: 50 } : {}),
        });
        return answer[0].generated_text.at(-1).content.trim();
      }
    }
  }
}
