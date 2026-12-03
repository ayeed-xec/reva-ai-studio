FROM pytorch/pytorch:2.14.1-cuda12.6-cudnn9-runtime@sha256:1262abc856a428933c0477b4be87079173a0b087b7691c47fcb396b7b5775c56

ENV PATH=/opt/venv/bin:$PATH \
    PIP_NO_CACHE_DIR=1 \
    PIP_DISABLE_PIP_VERSION_CHECK=1 \
    PYTHONDONTWRITEBYTECODE=1 \
    HOME=/home/reva \
    JUPYTER_RUNTIME_DIR=/tmp/jupyter-runtime \
    MPLCONFIGDIR=/tmp/matplotlib

RUN python3 -m venv --without-pip --system-site-packages /opt/venv \
    && pip --python /opt/venv/bin/python install \
    jupyterlab==4.6.6 \
    numpy==2.5.5 \
    pandas==3.1.2 \
    scikit-learn==1.9.1 \
    matplotlib==3.11.2

RUN useradd --create-home --uid 10001 --user-group --shell /bin/bash reva

COPY start-session /usr/local/bin/start-session

USER 10001:10001
WORKDIR /home/reva
EXPOSE 8888

CMD ["start-session"]
