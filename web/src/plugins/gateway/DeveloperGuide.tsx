import { Panel } from '../../ui/Panel';
import { Tabs } from '../../ui/Tabs';
import { chatModels, type AccessKeyGuide, type GatewayModel } from './api';
import { CopyBlock } from './CopyBlock';
import {
  anthropicBaseOf,
  anthropicCurl,
  anthropicPython,
  claudeToolVariables,
  curlWithVariable,
  keyInPowerShell,
  keyInTerminal,
  KEY_PLACEHOLDER,
  KEY_VARIABLE,
  MODEL_PLACEHOLDER,
  opencodeConfig,
  OPENCODE_FILE,
  OPENCODE_PROVIDER,
  pythonWithVariable,
} from './keyExamples';
import { resetsAt, tokens } from './usageApi';

interface DeveloperGuideProps {
  baseUrl: string;
  models: readonly GatewayModel[];
  guide: AccessKeyGuide | undefined;
}

function Step({ number, children }: { number: number; children: string }) {
  return (
    <p className="text-sm text-text">
      <span className="font-semibold text-ink">Step {String(number)}.</span> {children}
    </p>
  );
}

function limits(guide: AccessKeyGuide): string {
  const pace = `Each key may send up to ${tokens(guide.requests_per_minute)} requests a minute.`;
  if (guide.daily_tokens === null) {
    return pace;
  }
  const role = guide.role === null ? 'Your role' : `Your role, ${guide.role},`;
  return `${pace} ${role} may use up to ${tokens(guide.daily_tokens)} tokens a day through access keys; you have used ${tokens(guide.used_today)} so far today. The count starts again on ${resetsAt(guide.resets_at)}.`;
}

function KeyVariable() {
  return (
    <>
      <CopyBlock label="Line for your terminal" text={keyInTerminal(KEY_PLACEHOLDER)} />
      <p className="text-sm text-muted">
        Replace {KEY_PLACEHOLDER} with your access key. The studio shows a key only once, when you create it, so it
        is never filled in here. Add the line to ~/.bashrc or ~/.zshrc to keep it for every terminal. In Windows
        PowerShell use: <span className="font-mono text-xs">{keyInPowerShell(KEY_PLACEHOLDER).trim()}</span>
      </p>
    </>
  );
}

export function DeveloperGuide({ baseUrl, models, guide }: DeveloperGuideProps) {
  const ids = chatModels(models).map((model) => model.id);
  const input = { baseUrl, models: ids };
  const first = ids[0] ?? MODEL_PLACEHOLDER;
  return (
    <Panel
      title="Set up your coding tools"
      description="An access key works with opencode, Cline, Continue, Claude-compatible tools, the OpenAI and Anthropic libraries and curl."
    >
      <div className="flex flex-col gap-4">
        {guide === undefined ? null : <p className="text-sm text-muted">{limits(guide)}</p>}
        {ids.length === 0 ? (
          <p className="text-sm text-muted">
            No chat model is running for you right now, so the examples say {MODEL_PLACEHOLDER}. Open this page again
            when a model is running and they will name it.
          </p>
        ) : null}
        <Tabs
          label="Ways to use your key"
          tabs={[
            {
              id: 'opencode',
              label: 'opencode',
              panel: (
                <div className="flex flex-col gap-4">
                  <Step number={1}>Keep your key in a variable, so it never sits in a file you might share.</Step>
                  <KeyVariable />
                  <Step number={2}>{`Save this as ${OPENCODE_FILE}. It names this studio and every model your key can use.`}</Step>
                  <CopyBlock label="opencode configuration" text={opencodeConfig(input)} />
                  <Step number={3}>
                    {`Open a terminal in your project folder and run opencode. It starts with ${OPENCODE_PROVIDER}/${first}; type /models inside opencode to choose another.`}
                  </Step>
                </div>
              ),
            },
            {
              id: 'curl',
              label: 'curl',
              panel: (
                <div className="flex flex-col gap-4">
                  <KeyVariable />
                  <CopyBlock label="curl example" text={curlWithVariable(input)} />
                  <p className="text-sm text-muted">
                    The first command lists the models your key can use. The second asks one of them a question.
                  </p>
                </div>
              ),
            },
            {
              id: 'python',
              label: 'Python',
              panel: (
                <div className="flex flex-col gap-4">
                  <KeyVariable />
                  <CopyBlock label="Python example" text={pythonWithVariable(input)} />
                  <p className="text-sm text-muted">Install the library first with: pip install openai</p>
                </div>
              ),
            },
            {
              id: 'other',
              label: 'Cline, Continue and other tools',
              panel: (
                <div className="flex flex-col gap-4">
                  <p className="text-sm text-text">
                    In the tool&apos;s settings choose the provider called OpenAI Compatible, sometimes shown as
                    Custom OpenAI or OpenAI API, and fill in these three boxes.
                  </p>
                  <CopyBlock label="Base URL" text={baseUrl} />
                  <CopyBlock label="Model ID" text={first} />
                  {ids.length > 1 ? (
                    <p className="text-sm text-muted">Other model IDs you can use: {ids.slice(1).join(', ')}.</p>
                  ) : null}
                  <p className="text-sm text-text">
                    API key: paste your access key. If the tool can read a variable instead, point it at {KEY_VARIABLE}.
                  </p>
                </div>
              ),
            },
            {
              id: 'anthropic',
              label: 'Claude-compatible tools',
              panel: (
                <div className="flex flex-col gap-4">
                  <p className="text-sm text-text">
                    The studio also answers the Anthropic Messages API, so tools and libraries made for Claude work with
                    your key. Their base URL is the studio&apos;s gateway address without /v1, and the key goes in the
                    x-api-key header; Authorization: Bearer works too.
                  </p>
                  <CopyBlock label="Anthropic base URL" text={anthropicBaseOf(baseUrl)} />
                  <Step number={1}>Keep your key in a variable, so it never sits in a file you might share.</Step>
                  <KeyVariable />
                  <Step number={2}>
                    Set these variables in the same terminal. Claude Code and other tools built on the Anthropic SDK
                    read them; start the tool from that terminal.
                  </Step>
                  <CopyBlock label="Variables for Claude-compatible tools" text={claudeToolVariables(input)} />
                  <p className="text-sm text-muted">
                    In a tool with a settings page, choose the provider called Anthropic, paste the Anthropic base URL
                    into its base URL or endpoint box, paste your access key as the API key, and type {first} as the
                    model.
                  </p>
                  <CopyBlock label="Anthropic curl example" text={anthropicCurl(input)} />
                  <CopyBlock label="Anthropic Python example" text={anthropicPython(input)} />
                  <p className="text-sm text-muted">Install the library first with: pip install anthropic</p>
                </div>
              ),
            },
          ]}
        />
        <p className="text-sm text-muted">
          MCP servers, skills and agents run inside your coding tool on your own computer, not in the studio. Set them
          up in opencode or your editor as usual; the studio only answers the model requests they send with your key.
        </p>
      </div>
    </Panel>
  );
}
