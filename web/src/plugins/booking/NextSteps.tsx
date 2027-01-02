import { useWorkspace } from '../../shell/workspace';
import { ButtonLink } from '../../ui/Button';
import { Panel } from '../../ui/Panel';

const places = [
  { to: '/finetune', label: 'Fine-tune a model' },
  { to: '/my-models', label: 'Run one of my models' },
] as const;

export function NextSteps() {
  const { paths } = useWorkspace();
  const open = places.filter((place) => paths.has(place.to));
  return (
    <Panel title="Use your GPU now">
      <div className="flex flex-col gap-4">
        <p className="max-w-[68ch] text-sm text-text">
          {open.length === 0
            ? 'This page cannot open the session itself yet. Ask the AI Lab administrators how to connect to it.'
            : 'Start a fine-tuning run or one of your models on this booking. Either one closes your session; press Start session to open it again afterwards. This page cannot open the session itself yet: ask the AI Lab administrators how to connect to it.'}
        </p>
        {open.length === 0 ? null : (
          <div className="flex flex-wrap gap-2">
            {open.map((place) => (
              <ButtonLink key={place.to} to={place.to}>
                {place.label}
              </ButtonLink>
            ))}
          </div>
        )}
      </div>
    </Panel>
  );
}
