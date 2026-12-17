# REVA AI Studio for students

## Notebook versions

A version is a copy of your lab notebook, with its outputs, that you can come back to. You find them under **Versions** on the lab's notebook page.

### Save a version

1. Open the lab and press **Start**.
2. Press **Save version**.
3. Add a note if you like, for example "before trying a bigger learning rate", and press **Save version**.

The studio also keeps a version on its own:

- when you submit the lab for grading ("Automatic: submitted for grading");
- when you press **Stop notebook**, or leave a lab that runs in your browser ("Automatic: notebook stopped");
- just before you restore an older version ("Automatic: before a restore").

### Open, compare and restore

- **Open** shows a version to read. Nothing you do there changes your notebook.
- Tick two versions and press **Compare the two picked versions** to see what changed, cell by cell. Unchanged cells are hidden until you tick **Show unchanged cells**.
- **Restore** replaces your notebook with that version. Your notebook as it is now is saved as a version first, so you can always go back. Your notebook must be started to restore.

### Limits

- The studio keeps your 20 most recent versions for each lab. When there are more, the oldest automatic ones go first, then the oldest ones you saved.
- A notebook bigger than 20 MB cannot be saved as a version. Clear the large outputs (Edit, then Clear Outputs of All Cells), save, and try again.
- If your notebook stops on its own after 30 minutes of no activity, no version is made at that moment. Your work is still saved in the notebook itself.

Your teachers can read your versions for labs in their batches. Only you can restore them.

## Use the class model from opencode and your own code

An access key lets tools on your own computer use the studio's models: opencode, Cline, Continue, a Python script or curl. Anything that works with the OpenAI API works.

1. Open **My account**, then **Access keys**, and press **Create an access key**. Give it a name you will recognise, such as "My laptop", and choose how long it should work.
2. Copy the key when it is shown. The studio shows it only once. If you lose it, revoke it and create another.
3. Put the key in a variable in your terminal, so it is never written into a file you might share: `export REVA_API_KEY="your key"`. Add that line to `~/.bashrc` or `~/.zshrc` to keep it.
4. Under **Set up your coding tools**, copy the opencode configuration into `~/.config/opencode/opencode.json`. It already holds this studio's address and the models you can use, and reads your key from `REVA_API_KEY`.
5. Run `opencode` in your project folder. Type `/models` to choose another model.

The same panel has curl and Python examples and the three boxes other tools ask for: base URL, API key and model ID.

Your key is yours alone. Do not share it or commit it to a repository; what it uses counts against you. The page shows how many requests and tokens each key has used, and you can revoke a key there at any time. The administrators set how many keys you may hold and how long one may last.

Each key may send a set number of requests a minute, and your role may have a daily token limit for access keys; the page tells you both. Over either, your tool gets a "too many requests" answer that says when to try again. When the model is busy, class labs are answered first and key requests wait a little. During your own batch's lab, if the lab allows only hints or no AI help, your keys pause until the lab ends: use the AI help inside the lab instead. The pause is for access keys only; AI chat in the studio follows its own settings.

## Use embeddings in your notebook

An embedding turns a piece of text into a list of numbers, so texts with similar meaning end up close together. Labs on retrieval and semantic search use them: embed your passages once, embed each question, and pick the passages nearest to it.

The studio gives you the same embedding model the class cluster runs. You reach it with an access key, the same way you reach the chat model.

1. Open **My account**, then **Access keys**, and create a key if you do not have one. Copy it when it is shown; the studio shows it only once.
2. On the same page, **Use embeddings in your notebook** shows the example below with this studio's address and the name of the embedding model you can use. In the model list it is the one marked **Embeddings**.
3. Run it in your notebook, with your key in place of `YOUR_ACCESS_KEY`:

```python
from openai import OpenAI

client = OpenAI(
    base_url="https://<this studio>/api/gateway/v1",
    api_key="YOUR_ACCESS_KEY",
)

passages = [
    "A tensor is an array with any number of dimensions.",
    "Gradient descent moves the weights against the gradient.",
]
result = client.embeddings.create(
    model="bge-small-en-v1.5",
    input=passages,
)
vectors = [item.embedding for item in result.data]
print(len(vectors), "vectors of", len(vectors[0]), "numbers")
```

In a lab that runs in your browser you do not need a key: `import reva` and call `reva.embed(["first passage", "second passage"])`. It returns one list of numbers per text, in the same order.

### Limits

- Send up to 256 texts in one request, each up to about 8,000 tokens (roughly 6,000 words). Split longer passages into chunks first.
- Embeddings share your fair-use limits with chat: one request at a time, in the same queue. If you get "You already have the most requests allowed at once", wait for the earlier one to finish.
- If the studio says an administrator has turned the model off, it is off for everyone for now. Try again later, or ask your faculty.

## Use your access key in a coding tool

Your access key also works in coding tools that take an OpenAI-compatible provider, such as opencode. The class model can then call the tool's functions: read and edit files, run commands, and use the MCP servers and skills you set up in the tool. Those run on your computer; the studio only sees the requests.

1. Open **Access keys** and create a key. Put it in an environment variable, for example `export REVA_STUDIO_KEY=...`. Do not paste it into a file you commit.
2. Give the tool this studio's address, `https://<this studio>/api/gateway/v1`, and a model name from **Available models**.
3. For opencode, add a provider to `opencode.json`:

```json
{
  "$schema": "https://opencode.ai/config.json",
  "provider": {
    "reva-studio": {
      "npm": "@ai-sdk/openai-compatible",
      "name": "REVA AI Studio",
      "options": {
        "baseURL": "https://<this studio>/api/gateway/v1",
        "apiKey": "{env:REVA_STUDIO_KEY}"
      },
      "models": { "<MODEL_NAME>": { "name": "REVA class model" } }
    }
  }
}
```

### Limits

- Every request counts against your token budget. A coding tool sends its instructions and all its tools each time, so it uses far more tokens than Chat does.
- If the tool reports `prompt_over_cap`, the request is longer than the studio allows: start a new session, use fewer MCP servers, or ask your faculty member. If it reports `tool_calling_not_enabled`, the model cannot call tools yet; tell your faculty member.
- Pictures are not read on this route.
- Coding tools work with your personal access key only. The lab token your notebook uses during a lab cannot offer tools; a request that tries gets `tools_not_allowed_in_lab`.
