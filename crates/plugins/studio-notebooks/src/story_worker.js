import { loadPyodide } from './static/pyodide/pyodide.mjs';
import { Models } from './story-models.js';

const PACKAGE_NAME = /^[A-Za-z0-9_.-]+$/;

const ROWS_AT_ONCE = 512;
const WORKGROUP = 64;
const SHADER = `
struct Shape { rows: u32, columns: u32, width: u32, unused: u32 }
@group(0) @binding(0) var<uniform> shape: Shape;
@group(0) @binding(1) var<storage, read> left: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read> right: array<vec4<f32>>;
@group(0) @binding(3) var<storage, read_write> scores: array<f32>;
@compute @workgroup_size(${WORKGROUP})
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
  let row = id.y;
  let column = id.x;
  if (row >= shape.rows || column >= shape.columns) { return; }
  var total = 0.0;
  let a = row * shape.width;
  let b = column * shape.width;
  for (var i = 0u; i < shape.width; i++) { total += dot(left[a + i], right[b + i]); }
  scores[row * shape.columns + column] = total;
}`;

class Graphics {
  static async open() {
    const adapter = await self.navigator.gpu?.requestAdapter({ powerPreference: 'high-performance' });
    if (!adapter || adapter.info?.isFallbackAdapter || adapter.isFallbackAdapter) {
      return null;
    }
    const { maxStorageBufferBindingSize, maxBufferSize } = adapter.limits;
    const device = await adapter.requestDevice({ requiredLimits: { maxStorageBufferBindingSize, maxBufferSize } });
    const pipeline = await device.createComputePipelineAsync({
      layout: 'auto',
      compute: { module: device.createShaderModule({ code: SHADER }), entryPoint: 'main' },
    });
    return new Graphics(device, pipeline);
  }

  constructor(device, pipeline) {
    this.device = device;
    this.pipeline = pipeline;
    this.lost = false;
    device.lost.then(() => {
      this.lost = true;
    });
  }

  load(values, usage) {
    const buffer = this.device.createBuffer({ size: values.byteLength, usage: usage | GPUBufferUsage.COPY_DST });
    this.device.queue.writeBuffer(buffer, 0, values);
    return buffer;
  }

  async similarity(left, right, rows, columns, length) {
    const { device, pipeline } = this;
    const width = length / 4;
    const answer = new Float32Array(rows * columns);
    const owned = [];
    const own = (buffer) => {
      owned.push(buffer);
      return buffer;
    };
    device.pushErrorScope('validation');
    device.pushErrorScope('out-of-memory');
    try {
      const catalogue = own(this.load(right, GPUBufferUsage.STORAGE));
      const size = Math.min(ROWS_AT_ONCE, rows) * columns * 4;
      const scores = own(device.createBuffer({ size, usage: GPUBufferUsage.STORAGE | GPUBufferUsage.COPY_SRC }));
      const copy = own(device.createBuffer({ size, usage: GPUBufferUsage.MAP_READ | GPUBufferUsage.COPY_DST }));
      for (let start = 0; start < rows; start += ROWS_AT_ONCE) {
        const count = Math.min(ROWS_AT_ONCE, rows - start);
        const shape = own(this.load(new Uint32Array([count, columns, width, 0]), GPUBufferUsage.UNIFORM));
        const part = own(this.load(left.subarray(start * length, (start + count) * length), GPUBufferUsage.STORAGE));
        const encoder = device.createCommandEncoder();
        const pass = encoder.beginComputePass();
        pass.setPipeline(pipeline);
        pass.setBindGroup(
          0,
          device.createBindGroup({
            layout: pipeline.getBindGroupLayout(0),
            entries: [shape, catalogue, part, scores].map((buffer, place) => ({
              binding: [0, 2, 1, 3][place],
              resource: { buffer },
            })),
          }),
        );
        pass.dispatchWorkgroups(Math.ceil(columns / WORKGROUP), count);
        pass.end();
        const bytes = count * columns * 4;
        encoder.copyBufferToBuffer(scores, 0, copy, 0, bytes);
        device.queue.submit([encoder.finish()]);
        await copy.mapAsync(GPUMapMode.READ, 0, bytes);
        answer.set(new Float32Array(copy.getMappedRange(0, bytes)), start * columns);
        copy.unmap();
      }
    } finally {
      for (const buffer of owned) {
        buffer.destroy();
      }
    }
    const problem = (await device.popErrorScope()) ?? (await device.popErrorScope());
    if (problem) {
      throw new Error(problem.message);
    }
    return answer;
  }
}

let graphics = null;
let graphicsUsed = false;
let models = null;
let running = null;
let python = null;
let story = null;
let queue = Promise.resolve();

const graphicsModule = {
  ready: () => graphics !== null && !graphics.lost,
  similarity: async (left, right, rows, columns, length) => {
    const answer = await graphics.similarity(left, right, rows, columns, length);
    graphicsUsed = true;
    return answer;
  },
};

let shown = '';

const told = (progress) => {
  const next = `${progress.label} ${Math.floor(progress.part * 50)}`;
  if (next !== shown) {
    shown = next;
    self.postMessage({ type: 'progress', id: running, progress });
  }
};

const modelsModule = {
  can: (name) => models.can(name),
  run: async (name, items, options) => {
    const answers = await models.run(name, items.toJs({ dict_converter: Object.fromEntries }), JSON.parse(options), told);
    graphicsUsed ||= models.usesGpu(name);
    return JSON.stringify(answers);
  },
};

const memory = () => Math.round(python._module.HEAPU8.byteLength / 2 ** 20);

async function start({ packages, compute }) {
  const [runtime, source, opened] = await Promise.all([
    loadPyodide({ indexURL: new URL('./static/pyodide/', import.meta.url).href }),
    fetch(new URL('./story.py', import.meta.url)).then((answer) => {
      if (!answer.ok) {
        throw new Error('The story helper could not be loaded.');
      }
      return answer.text();
    }),
    compute === 'gpu' ? Graphics.open().catch(() => null) : null,
  ]);
  graphics = opened;
  models = new Models(import.meta.url, graphics !== null);
  python = runtime;
  python.registerJsModule('reva_graphics', graphicsModule);
  python.registerJsModule('reva_models', modelsModule);
  python.FS.writeFile('/home/pyodide/reva_story_kernel.py', source);
  await python.loadPackage(
    packages.filter((name) => PACKAGE_NAME.test(name)),
    { messageCallback: () => {} },
  );
  story = python.pyimport('reva_story_kernel');
  return { gpu: graphics !== null, memory: memory() };
}

async function run({ id, code }) {
  await python.loadPackagesFromImports(code, { messageCallback: () => {} }).catch(() => undefined);
  graphicsUsed = false;
  running = id;
  const began = performance.now();
  await story.run(code, (output) => {
    self.postMessage({ type: 'output', id, output: JSON.parse(output) });
  });
  return { seconds: (performance.now() - began) / 1000, gpu: graphicsUsed, memory: memory() };
}

const actions = {
  start,
  run,
  check: ({ code }) => JSON.parse(story.check(code)),
  call: ({ name, values }) => JSON.parse(story.call(name, JSON.stringify(values))),
};

self.onmessage = ({ data }) => {
  queue = queue.then(async () => {
    try {
      const value = await actions[data.type](data);
      self.postMessage({ type: 'done', id: data.id, value: value ?? null });
    } catch (error) {
      self.postMessage({ type: 'failed', id: data.id, message: String(error?.message ?? error) });
    }
  });
};
