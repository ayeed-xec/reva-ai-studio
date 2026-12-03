FROM pytorch/pytorch:2.14.1-cuda12.6-cudnn9-runtime@sha256:1262abc856a428933c0477b4be87079173a0b087b7691c47fcb396b7b5775c56

ENV PATH=/opt/venv/bin:$PATH \
    PIP_NO_CACHE_DIR=1 \
    PIP_DISABLE_PIP_VERSION_CHECK=1 \
    PYTHONDONTWRITEBYTECODE=1 \
    PYTHONPATH=/opt/reva \
    HOME=/home/reva \
    HF_HOME=/tmp/huggingface

RUN python3 -m venv --without-pip --system-site-packages /opt/venv \
    && pip --python /opt/venv/bin/python install \
    transformers==5.25.1 \
    peft==0.22.0 \
    accelerate==1.16.0 \
    bitsandbytes==0.50.2

RUN useradd --create-home --uid 10001 --user-group --shell /bin/bash reva \
    && mkdir -p /artefacts/finetune \
    && chown -R 10001:10001 /artefacts

COPY reva_train /opt/reva/reva_train

USER 10001:10001
WORKDIR /home/reva

CMD ["python", "-m", "reva_train"]
