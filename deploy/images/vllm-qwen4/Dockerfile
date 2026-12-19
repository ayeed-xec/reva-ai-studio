FROM docker.io/vllm/vllm-openai@sha256:63a160daa7b2c7eac713d2097c6d84d52d4ccf9a935788acdd610a563d39d286
RUN mkdir -p /opt/venv/bin && ln -s /usr/local/bin/vllm /opt/venv/bin/vllm && /opt/venv/bin/vllm --version
