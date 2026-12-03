import { useState, type FormEvent } from 'react';
import { Button } from '../../ui/Button';
import { Field, Select, TextInput } from '../../ui/Field';
import type { BookingOption, LoraRank, NewRun, RunOptions, Template } from './api';

const RANKS: readonly LoraRank[] = [4, 8, 16, 32, 64];
const DEFAULT_RANK: LoraRank = 16;

interface NewRunFormProps {
  options: RunOptions;
  bookings: readonly BookingOption[];
  starting: boolean;
  failure: string | undefined;
  onStart: (run: NewRun) => void;
}

function bookingLabel(booking: BookingOption) {
  const until = new Date(booking.ends_at).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' });
  return `${booking.slice} · ${String(booking.memory_gib)} GB · until ${until}`;
}

function billions(millions: number) {
  return `${(millions / 1000).toFixed(1)} B`;
}

export function NewRunForm({ options, bookings, starting, failure, onStart }: NewRunFormProps) {
  const models = options.models.filter((model) => model.allowed);
  const student = options.scope === 'student';
  const [name, setName] = useState('');
  const [bookingId, setBookingId] = useState(bookings.at(0)?.id ?? '');
  const [template, setTemplate] = useState<Template>('lora');
  const [baseModel, setBaseModel] = useState(models.at(0)?.id ?? '');
  const [dataset, setDataset] = useState('');
  const [rank, setRank] = useState<LoraRank>(DEFAULT_RANK);
  const [epochs, setEpochs] = useState('3');
  const summary =
    options.templates.find((option) => option.id === template)?.summary ?? 'Choose how the adapters are trained.';

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    onStart({
      name: name.trim(),
      booking_id: bookingId,
      template,
      base_model: baseModel,
      dataset: dataset.trim(),
      lora_rank: rank,
      epochs: Number(epochs),
    });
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
      <Field
        label="Booking"
        hint={
          student
            ? `Students fine-tune on a ${String(options.student_limits.slice_memory_gib)} GB slice, so only those bookings are listed.`
            : 'The run stops when the booking ends; checkpoints are kept.'
        }
      >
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
      <Field label="Template" hint={summary}>
        {(control) => (
          <Select
            {...control}
            value={template}
            options={options.templates.map((option) => ({ value: option.id, label: option.label }))}
            onChange={(event) => {
              const chosen = options.templates.find((option) => option.id === event.target.value);
              if (chosen !== undefined) {
                setTemplate(chosen.id);
              }
            }}
          />
        )}
      </Field>
      <Field
        label="Base model"
        hint={
          student
            ? `Students fine-tune models of up to ${billions(options.student_limits.max_parameters_millions)} parameters.`
            : 'Every model in the catalogue is open to you.'
        }
      >
        {(control) => (
          <Select
            {...control}
            value={baseModel}
            options={models.map((model) => ({
              value: model.id,
              label: `${model.label} · ${billions(model.parameters_millions)} parameters`,
            }))}
            onChange={(event) => {
              setBaseModel(event.target.value);
            }}
          />
        )}
      </Field>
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
      <div className="grid grid-cols-2 gap-4">
        <Field label="LoRA rank" hint="Higher ranks learn more and use more memory.">
          {(control) => (
            <Select
              {...control}
              value={String(rank)}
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
      <p className="text-sm text-muted">
        Your session will close while the run uses the GPU. Your run&apos;s results are kept, but files saved only
        inside the session are not.
      </p>
      <div>
        <Button type="submit" variant="primary" disabled={starting}>
          {starting ? 'Starting the run' : 'Start run'}
        </Button>
      </div>
    </form>
  );
}
