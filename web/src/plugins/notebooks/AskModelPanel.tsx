import { Panel } from '../../ui/Panel';

export const askModelSnippet = `from reva import ask
print(ask("Say hello"))`;

export function AskModelPanel() {
  return (
    <Panel title="How to ask the model from your notebook">
      <p className="text-sm text-text">Paste this into a notebook cell and run it. The answer appears under the cell.</p>
      <pre className="mt-3 overflow-x-auto rounded-box border border-line bg-side p-3 font-mono text-sm text-ink">
        {askModelSnippet}
      </pre>
      <p className="mt-2 text-sm text-muted">
        For a conversation, use chat with a list of messages, for example{' '}
        <code className="font-mono">{'chat([{"role": "user", "content": "Hi"}])'}</code>.
      </p>
    </Panel>
  );
}
