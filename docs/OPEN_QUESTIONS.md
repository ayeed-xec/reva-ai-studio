# Open questions

Questions raised while building. Each names the work package that raised it and what is blocked. Questions known at design time are in ARCHITECTURE.md section 15.

## WP-11 vLLM router

1. The routers' `GET /v1/models` does not say what a model serves, so the adapter treats a model as an embedding model only when it appears in that tier's `embedding_models` setting; every other listed model is offered for chat and completions. Can the routers report each model's task (vLLM's `--task` or the model card), or should the platform keep this list? Until one of these is decided, a newly deployed embedding model appears as a chat model until it is added to the configuration.
2. The stream fixture in `crates/studio-cluster/tests/vllm/fixtures/` follows vLLM's documented chunk format; re-record it from each router once REVA AI Studio's router keys exist, to confirm the routers pass chunks through unchanged.
