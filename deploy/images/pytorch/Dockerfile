FROM pytorch/pytorch:2.14.1-cuda12.6-cudnn9-runtime@sha256:1262abc856a428933c0477b4be87079173a0b087b7691c47fcb396b7b5775c56

ENV PYTHONDONTWRITEBYTECODE=1 \
    HOME=/home/reva

RUN useradd --create-home --uid 10001 --user-group --shell /bin/bash reva \
    && mkdir /checkpoints \
    && chown 10001:10001 /checkpoints

USER 10001:10001
WORKDIR /home/reva
