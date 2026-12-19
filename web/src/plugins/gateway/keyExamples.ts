export const MODEL_PLACEHOLDER = 'MODEL_NAME';
export const EMBEDDING_MODEL_PLACEHOLDER = 'EMBEDDING_MODEL_NAME';
export const KEY_PLACEHOLDER = 'YOUR_ACCESS_KEY';
export const KEY_VARIABLE = 'REVA_API_KEY';
export const OPENCODE_FILE = '~/.config/opencode/opencode.json';
export const OPENCODE_PROVIDER = 'reva';
const GATEWAY_PATH = '/api/gateway/v1';

export interface KeyExampleInput {
  baseUrl: string;
  secret: string;
  model: string | undefined;
}

export interface ToolExampleInput {
  baseUrl: string;
  models: readonly string[];
}

export function baseUrlOf(served: string | null | undefined): string {
  return served ?? `${window.location.origin}${GATEWAY_PATH}`;
}

export function anthropicBaseOf(baseUrl: string): string {
  return baseUrl.replace(/\/v1\/?$/, '');
}

function modelOf({ model }: KeyExampleInput) {
  return model ?? MODEL_PLACEHOLDER;
}

function firstOf({ models }: ToolExampleInput) {
  return models[0] ?? MODEL_PLACEHOLDER;
}

export function pythonExample(input: KeyExampleInput): string {
  return `from openai import OpenAI

client = OpenAI(
    base_url="${input.baseUrl}",
    api_key="${input.secret}",
)

reply = client.chat.completions.create(
    model="${modelOf(input)}",
    messages=[{"role": "user", "content": "Explain what a tensor is in one sentence."}],
)
print(reply.choices[0].message.content)
`;
}

export function curlExample(input: KeyExampleInput): string {
  return `curl ${input.baseUrl}/chat/completions \\
  -H "Authorization: Bearer ${input.secret}" \\
  -H "Content-Type: application/json" \\
  -d '{"model": "${modelOf(input)}", "messages": [{"role": "user", "content": "Hello"}]}'
`;
}

export function embeddingsExample(input: KeyExampleInput): string {
  return `from openai import OpenAI

client = OpenAI(
    base_url="${input.baseUrl}",
    api_key="${input.secret}",
)

passages = [
    "A tensor is an array with any number of dimensions.",
    "Gradient descent moves the weights against the gradient.",
]
result = client.embeddings.create(
    model="${input.model ?? EMBEDDING_MODEL_PLACEHOLDER}",
    input=passages,
)
vectors = [item.embedding for item in result.data]
print(len(vectors), "vectors of", len(vectors[0]), "numbers")
`;
}

export function keyInTerminal(secret: string): string {
  return `export ${KEY_VARIABLE}="${secret}"\n`;
}

export function keyInPowerShell(secret: string): string {
  return `setx ${KEY_VARIABLE} "${secret}"\n`;
}

export function opencodeConfig(input: ToolExampleInput): string {
  const ids = input.models.length === 0 ? [MODEL_PLACEHOLDER] : input.models;
  const config = {
    $schema: 'https://opencode.ai/config.json',
    provider: {
      [OPENCODE_PROVIDER]: {
        npm: '@ai-sdk/openai-compatible',
        name: 'REVA AI Studio',
        options: { baseURL: input.baseUrl, apiKey: `{env:${KEY_VARIABLE}}` },
        models: Object.fromEntries(ids.map((id) => [id, { name: id }])),
      },
    },
    model: `${OPENCODE_PROVIDER}/${firstOf(input)}`,
  };
  return `${JSON.stringify(config, null, 2)}\n`;
}

export function curlWithVariable(input: ToolExampleInput): string {
  return `curl ${input.baseUrl}/models \\
  -H "Authorization: Bearer $${KEY_VARIABLE}"

curl ${input.baseUrl}/chat/completions \\
  -H "Authorization: Bearer $${KEY_VARIABLE}" \\
  -H "Content-Type: application/json" \\
  -d '{"model": "${firstOf(input)}", "messages": [{"role": "user", "content": "Hello"}]}'
`;
}

export function pythonWithVariable(input: ToolExampleInput): string {
  return `import os

from openai import OpenAI

client = OpenAI(
    base_url="${input.baseUrl}",
    api_key=os.environ["${KEY_VARIABLE}"],
)

reply = client.chat.completions.create(
    model="${firstOf(input)}",
    messages=[{"role": "user", "content": "Explain what a tensor is in one sentence."}],
)
print(reply.choices[0].message.content)
`;
}

export function claudeToolVariables(input: ToolExampleInput): string {
  const model = firstOf(input);
  return `export ANTHROPIC_BASE_URL="${anthropicBaseOf(input.baseUrl)}"
export ANTHROPIC_API_KEY="$${KEY_VARIABLE}"
export ANTHROPIC_MODEL="${model}"
export ANTHROPIC_DEFAULT_HAIKU_MODEL="${model}"
`;
}

export function anthropicCurl(input: ToolExampleInput): string {
  return `curl ${anthropicBaseOf(input.baseUrl)}/v1/messages \\
  -H "x-api-key: $${KEY_VARIABLE}" \\
  -H "anthropic-version: 2023-06-01" \\
  -H "Content-Type: application/json" \\
  -d '{"model": "${firstOf(input)}", "max_tokens": 1024, "messages": [{"role": "user", "content": "Hello"}]}'
`;
}

export function anthropicPython(input: ToolExampleInput): string {
  return `import os

import anthropic

client = anthropic.Anthropic(
    base_url="${anthropicBaseOf(input.baseUrl)}",
    api_key=os.environ["${KEY_VARIABLE}"],
)

reply = client.messages.create(
    model="${firstOf(input)}",
    max_tokens=1024,
    messages=[{"role": "user", "content": "Explain what a tensor is in one sentence."}],
)
print(reply.content[0].text)
`;
}
