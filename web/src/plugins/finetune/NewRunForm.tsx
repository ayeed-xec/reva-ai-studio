import { useId, useState, type FormEvent } from 'react';
import { Button } from '../../ui/Button';
import { Field, Select, TextInput } from '../../ui/Field';
import type { BookingOption, DataRecipe, Engine, LoraRank, NewRun, RunOptions, Template } from './api';

const RANKS: readonly LoraRank[] = [4, 8, 16, 32, 64];
const DEFAULT_RANK: LoraRank = 16;

type Strategy = DataRecipe['strategy'];

interface Columns {
  strategy: Strategy;
  question: string;
  answer: string;
  passage: string;
  text: string;
}

const STRATEGIES: readonly { value: Strategy; label: string }[] = [
  { value: 'qa', label: 'Questions and answers' },
  { value: 'rag', label: 'Questions with supporting passages' },
  { value: 'pretrain', label: 'Plain text' },
];

interface NewRunFormProps {
  options: RunOptions;
  bookings: readonly BookingOption[];
  starting: boolean;
  failure: string | undefined;
  onStart: (run: NewRun) => void;
}

function bookingLabel(booking: BookingOption) {
  const until = new Date(booking.ends_at).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' });
  return `${booking.slice} · GPU share (${String(booking.memory_gib)} GB) · until ${until}`;
}

function billions(millions: number) {
  return `${(millions / 1000).toFixed(1)} B`;
}

interface EngineChoiceProps {
  engine: Engine;
  canUseStandard: boolean;
  freeSlots: number | null;
  onChange: (engine: Engine) => void;
}

function EngineChoice({ engine, canUseStandard, freeSlots, onChange }: EngineChoiceProps) {
  const baseId = useId();
  const slots =
    freeSlots === null ? 'Runs wait in a queue until a place is free.' : `${String(freeSlots)} of 4 places free right now.`;
  const choices: readonly { value: Engine; label: string; hint: string; disabled: boolean }[] = [
    {
      value: 'standard',
      label: 'Standard (GPU only)',
      hint: canUseStandard
        ? 'Runs inside your GPU booking. Best when the model fits the GPU.'
        : 'Needs a booking. Book a GPU first to use this engine.',
      disabled: !canUseStandard,
    },
    {
      value: 'aidaptiv',
      label: 'aiDAPTIV (GPU + SSD offload, for large models)',
      hint: `Trains models too large for the GPU by moving part of the work to fast storage. No booking needed. ${slots}`,
      disabled: false,
    },
  ];
  return (
    <fieldset className="flex flex-col gap-2">
      <legend className="text-xs font-semibold text-ink">Engine</legend>
      {choices.map((choice) => (
        <div key={choice.value} className="flex items-start gap-2 text-sm">
          <input
            id={`${baseId}-${choice.value}`}
            type="radio"
            name="engine"
            className="mt-1"
            aria-describedby={`${baseId}-${choice.value}-hint`}
            value={choice.value}
            checked={engine === choice.value}
            disabled={choice.disabled}
            onChange={() => {
              onChange(choice.value);
            }}
          />
          <div>
            <label htmlFor={`${baseId}-${choice.value}`} className="font-medium text-ink">
              {choice.label}
            </label>
            <p id={`${baseId}-${choice.value}-hint`} className="text-xs text-muted">
              {choice.hint}
            </p>
          </div>
        </div>
      ))}
    </fieldset>
  );
}

interface DatasetColumnsProps {
  recipe: Columns;
  onChange: (recipe: Columns) => void;
}

function DatasetColumns({ recipe, onChange }: DatasetColumnsProps) {
  const column = (label: string, value: string, set: (value: string) => Columns) => (
    <Field label={label}>
      {(control) => (
        <TextInput
          {...control}
          required
          maxLength={64}
          value={value}
          onChange={(event) => {
            onChange(set(event.target.value));
          }}
        />
      )}
    </Field>
  );
  return (
    <details className="rounded-box border border-line p-3">
      <summary className="cursor-pointer text-xs font-semibold text-ink">Dataset columns</summary>
      <div className="mt-3 flex flex-col gap-4">
        <Field label="What the dataset holds" hint="Each row of the dataset file is one example.">
          {(control) => (
            <Select
              {...control}
              value={recipe.strategy}
              options={STRATEGIES}
              onChange={(event) => {
                const chosen = STRATEGIES.find((option) => option.value === event.target.value);
                if (chosen !== undefined) {
                  onChange({ ...recipe, strategy: chosen.value });
                }
              }}
            />
          )}
        </Field>
        {recipe.strategy === 'pretrain' ? (
          column('Text column', recipe.text, (text) => ({ ...recipe, text }))
        ) : (
          <div className="grid grid-cols-2 gap-4">
            {column('Question column', recipe.question, (question) => ({ ...recipe, question }))}
            {column('Answer column', recipe.answer, (answer) => ({ ...recipe, answer }))}
          </div>
        )}
        {recipe.strategy === 'rag'
          ? column('Passage column', recipe.passage, (passage) => ({ ...recipe, passage }))
          : null}
      </div>
    </details>
  );
}

function recipeOf(columns: Columns): DataRecipe {
  if (columns.strategy === 'pretrain') {
    return { strategy: 'pretrain', text_key: columns.text.trim() };
  }
  const pair = { question_key: columns.question.trim(), answer_key: columns.answer.trim() };
  return columns.strategy === 'rag'
    ? { strategy: 'rag', ...pair, rag_keys: [columns.passage.trim()] }
    : { strategy: 'qa', ...pair };
}

export function NewRunForm({ options, bookings, starting, failure, onStart }: NewRunFormProps) {
  const models = options.models;
  const aidaptiv = options.aidaptiv;
  const [engine, setEngine] = useState<Engine>(bookings.length === 0 && aidaptiv !== null ? 'aidaptiv' : 'standard');
  const [name, setName] = useState('');
  const [bookingId, setBookingId] = useState(bookings.at(0)?.id ?? '');
  const [template, setTemplate] = useState<Template>('lora');
  const [baseModel, setBaseModel] = useState(models.at(0)?.id ?? '');
  const [dataset, setDataset] = useState('');
  const [rank, setRank] = useState<LoraRank>(DEFAULT_RANK);
  const [epochs, setEpochs] = useState('3');
  const [continueFrom, setContinueFrom] = useState('');
  const [recipe, setRecipe] = useState<Columns>({
    strategy: 'qa',
    question: 'question',
    answer: 'answer',
    passage: 'context',
    text: 'text',
  });
  const offered = options.templates.filter((option) =>
    engine === 'aidaptiv' ? (aidaptiv?.templates.includes(option.id) ?? false) : option.id !== 'full',
  );
  const summary =
    offered.find((option) => option.id === template)?.summary ?? 'Choose how the adapters are trained.';
  const continuable =
    engine === 'standard' ? options.continuable.filter((run) => run.template === template) : [];
  const earlier = continuable.find((run) => run.id === continueFrom);
  const chosenModel = earlier?.base_model ?? baseModel;
  const chosenRank = RANKS.find((option) => option === earlier?.lora_rank) ?? rank;
  const model = models.find((option) => option.id === chosenModel);
  const gpuGib = Math.max(0, ...bookings.map((booking) => booking.memory_gib)) || (aidaptiv?.slice_memory_gib ?? 0);
  const needsGib = model === undefined ? 0 : template === 'full' ? model.full_gib : model.lora_gib;
  const suggestAidaptiv = engine === 'standard' && aidaptiv !== null && needsGib > gpuGib;

  function chooseEngine(chosen: Engine) {
    setEngine(chosen);
    const allowed = chosen === 'aidaptiv' ? (aidaptiv?.templates ?? []) : ['lora', 'qlora'];
    if (!allowed.includes(template)) {
      setTemplate('lora');
    }
  }

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const common = {
      name: name.trim(),
      template,
      base_model: chosenModel,
      dataset: dataset.trim(),
      lora_rank: chosenRank,
      epochs: Number(epochs),
    };
    onStart(
      engine === 'aidaptiv'
        ? { ...common, engine: 'aidaptiv', data: recipeOf(recipe) }
        : { ...common, booking_id: bookingId, ...(earlier === undefined ? {} : { continue_from: earlier.id }) },
    );
  }

  return (
    <form aria-label="New fine-tune run" onSubmit={submit} className="flex max-w-xl flex-col gap-4">
      <Field label="Run name" hint="A short name you will recognise, such as headlines-lora-2.">
        {(control) => (
          <TextInput
            {...control}
            required
            maxLength={80}
            value={name}
            onChange={(event) => {
              setName(event.target.value);
            }}
          />
        )}
      </Field>
      {aidaptiv === null ? null : (
        <EngineChoice
          engine={engine}
          canUseStandard={bookings.length > 0}
          freeSlots={aidaptiv.free_slots}
          onChange={chooseEngine}
        />
      )}
      {engine === 'standard' ? (
        <Field label="Booking" hint="The run stops when the booking ends; checkpoints are kept.">
          {(control) => (
            <Select
              {...control}
              value={bookingId}
              options={bookings.map((booking) => ({ value: booking.id, label: bookingLabel(booking) }))}
              onChange={(event) => {
                setBookingId(event.target.value);
              }}
            />
          )}
        </Field>
      ) : null}
      <Field label="Template" hint={summary}>
        {(control) => (
          <Select
            {...control}
            value={template}
            options={offered.map((option) => ({ value: option.id, label: option.label }))}
            onChange={(event) => {
              const chosen = offered.find((option) => option.id === event.target.value);
              if (chosen !== undefined) {
                setTemplate(chosen.id);
              }
            }}
          />
        )}
      </Field>
      {continuable.length === 0 ? null : (
        <Field
          label="Continue from"
          hint="Train the adapter of one of your finished runs further on a new dataset. It keeps that run's base model and LoRA rank."
        >
          {(control) => (
            <Select
              {...control}
              value={earlier?.id ?? ''}
              options={[
                { value: '', label: 'A new adapter' },
                ...continuable.map((run) => ({ value: run.id, label: run.name })),
              ]}
              onChange={(event) => {
                setContinueFrom(event.target.value);
              }}
            />
          )}
        </Field>
      )}
      <Field
        label="Base model"
        hint={
          earlier === undefined
            ? 'Every model in the catalogue is open to you.'
            : `Kept from ${earlier.name}, the run this one continues.`
        }
      >
        {(control) => (
          <Select
            {...control}
            disabled={earlier !== undefined}
            value={chosenModel}
            options={models.map((option) => ({
              value: option.id,
              label: `${option.label} · ${billions(option.parameters_millions)} parameters`,
            }))}
            onChange={(event) => {
              setBaseModel(event.target.value);
            }}
          />
        )}
      </Field>
      {suggestAidaptiv ? (
        <div role="status" className="flex flex-col items-start gap-2 rounded-box border border-line bg-side p-3 text-sm">
          <p>
            This model needs about {String(needsGib)} GB to train, more than the {String(gpuGib)} GB your GPU has. The
            aiDAPTIV engine can train it.
          </p>
          <Button
            onClick={() => {
              chooseEngine('aidaptiv');
            }}
          >
            Use aiDAPTIV
          </Button>
        </div>
      ) : null}
      <Field label="Dataset" hint="The dataset path, such as y3/amazon_reviews_polarity.">
        {(control) => (
          <TextInput
            {...control}
            required
            value={dataset}
            onChange={(event) => {
              setDataset(event.target.value);
            }}
          />
        )}
      </Field>
      {engine === 'aidaptiv' ? <DatasetColumns recipe={recipe} onChange={setRecipe} /> : null}
      <div className="grid grid-cols-2 gap-4">
        {template === 'full' ? null : (
          <Field
            label="LoRA rank"
            hint={
              earlier === undefined ? 'Higher ranks learn more and use more memory.' : `Kept from ${earlier.name}.`
            }
          >
            {(control) => (
              <Select
                {...control}
                disabled={earlier !== undefined}
                value={String(chosenRank)}
                options={RANKS.map((option) => ({ value: String(option), label: String(option) }))}
                onChange={(event) => {
                  const chosen = RANKS.find((option) => String(option) === event.target.value);
                  if (chosen !== undefined) {
                    setRank(chosen);
                  }
                }}
              />
            )}
          </Field>
        )}
        <Field label="Epochs" hint="1 to 10 passes over the dataset.">
          {(control) => (
            <TextInput
              {...control}
              type="number"
              min={1}
              max={10}
              required
              value={epochs}
              onChange={(event) => {
                setEpochs(event.target.value);
              }}
            />
          )}
        </Field>
      </div>
      {failure === undefined ? null : (
        <p role="alert" className="text-sm font-medium text-err">
          {failure}
        </p>
      )}
      {engine === 'standard' ? (
        <p className="text-sm text-muted">
          Your session will close while the run uses the GPU. Your run&apos;s results are kept, but files saved only
          inside the session are not.
        </p>
      ) : (
        <p className="text-sm text-muted">
          The run waits in a queue until the GPU and storage are free, then trains on its own. Your session stays open.
        </p>
      )}
      <div>
        <Button type="submit" variant="primary" disabled={starting}>
          {starting ? 'Starting the run' : 'Start run'}
        </Button>
      </div>
    </form>
  );
}
