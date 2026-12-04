import { useId, useState } from 'react';
import { Button } from '../../ui/Button';
import { Field, TextArea } from '../../ui/Field';
import type { PredictionSpec } from './textbook';

type Choice = number | 'unknown';

function verdict(spec: PredictionSpec, choice: Choice): string {
  if (choice === 'unknown') {
    return 'You said you did not know. That is a fine place to start.';
  }
  return choice === spec.answer ? 'Your prediction was right.' : `You predicted: ${spec.options[choice] ?? ''}.`;
}

export function Prediction({ spec }: { spec: PredictionSpec }) {
  const name = useId();
  const [choice, setChoice] = useState<Choice>();
  const [confidence, setConfidence] = useState(50);
  const [thinking, setThinking] = useState('');
  const [committed, setCommitted] = useState(false);
  const unsure = choice === 'unknown';

  return (
    <section aria-label="Make a prediction" className="flex flex-col gap-3 rounded-box border border-info bg-info-bg p-3 text-sm text-ink">
      <fieldset disabled={committed} className="flex flex-col gap-1.5">
        <legend className="mb-1 font-semibold">Predict first: {spec.question}</legend>
        {spec.options.map((option, index) => (
          <label key={option} className="flex items-center gap-2">
            <input
              type="radio"
              name={name}
              checked={choice === index}
              onChange={() => {
                setChoice(index);
              }}
            />
            {option}
          </label>
        ))}
        <label className="flex items-center gap-2">
          <input
            type="radio"
            name={name}
            checked={unsure}
            onChange={() => {
              setChoice('unknown');
            }}
          />
          I don&apos;t know
        </label>
      </fieldset>
      <label className="flex flex-col gap-1 text-xs font-semibold">
        How sure are you? {unsure ? 'Not sure' : `${String(confidence)}%`}
        <input
          type="range"
          min={0}
          max={100}
          step={5}
          value={confidence}
          aria-valuetext={`${String(confidence)}%`}
          disabled={committed || unsure}
          onChange={(event) => {
            setConfidence(Number(event.target.value));
          }}
        />
      </label>
      <Field label="Your thinking" hint="Optional: say why you chose this before you see the answer.">
        {(control) => (
          <TextArea
            {...control}
            value={thinking}
            disabled={committed}
            onChange={(event) => {
              setThinking(event.target.value);
            }}
          />
        )}
      </Field>
      {committed ? (
        <div role="status" className="flex flex-col gap-1">
          <p className="font-semibold">Answer: {spec.options[spec.answer]}</p>
          <p>
            {verdict(spec, choice ?? 'unknown')}
            {unsure ? '' : ` You were ${String(confidence)}% sure.`}
          </p>
          {spec.explanation === '' ? null : <p>{spec.explanation}</p>}
        </div>
      ) : (
        <div>
          <Button
            variant="primary"
            disabled={choice === undefined}
            onClick={() => {
              setCommitted(true);
            }}
          >
            Commit and show the answer
          </Button>
        </div>
      )}
    </section>
  );
}
