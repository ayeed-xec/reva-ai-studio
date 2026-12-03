FROM python:3.12-slim@sha256:5b5fe805d367f8f5a359ded6ab2652b7f9a206453ee6ee789c0045ba6ec15016

ENV PIP_NO_CACHE_DIR=1 \
    PIP_DISABLE_PIP_VERSION_CHECK=1 \
    PYTHONDONTWRITEBYTECODE=1 \
    HOME=/tmp \
    HF_HOME=/tmp/huggingface

RUN pip install huggingface_hub==2.5.0 && hf --help >/dev/null

RUN useradd --no-create-home --uid 10001 --user-group --shell /usr/sbin/nologin helper

USER 10001:10001
WORKDIR /tmp
