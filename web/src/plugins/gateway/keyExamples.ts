export const MODEL_PLACEHOLDER = 'MODEL_NAME';
export const EMBEDDING_MODEL_PLACEHOLDER = 'EMBEDDING_MODEL_NAME';
export const KEY_PLACEHOLDER = 'YOUR_ACCESS_KEY';

export interface KeyExampleInput {
  address: string;
  secret: string;
  model: string | undefined;
}

function modelOf({ model }: KeyExampleInput) {
  return model ?? MODEL_PLACEHOLDER;
}

export function pythonExample(input: KeyExampleInput): string {
  return `from openai import OpenAI

client = OpenAI(
    base_url="${input.address}/api/gateway/v1",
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
  return `curl ${input.address}/api/gateway/v1/chat/completions \\
  -H "Authorization: Bearer ${input.secret}" \\
  -H "Content-Type: application/json" \\
  -d '{"model": "${modelOf(input)}", "messages": [{"role": "user", "content": "Hello"}]}'
`;
}

export function embeddingsExample(input: KeyExampleInput): string {
  return `from openai import OpenAI

client = OpenAI(
    base_url="${input.address}/api/gateway/v1",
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
