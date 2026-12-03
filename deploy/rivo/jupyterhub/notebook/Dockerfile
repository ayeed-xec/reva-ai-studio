FROM python:3.12-slim

ENV PIP_NO_CACHE_DIR=1 \
    PIP_DISABLE_PIP_VERSION_CHECK=1 \
    PYTHONDONTWRITEBYTECODE=1

RUN pip install --index-url https://download.pytorch.org/whl/cpu torch==2.15.0

COPY requirements.txt /opt/reva/requirements.txt
RUN pip install --requirement /opt/reva/requirements.txt

RUN useradd --create-home --uid 1000 --user-group --shell /bin/bash student

COPY start-notebook.sh /opt/reva/start-notebook.sh

ENV HOME=/home/student \
    JUPYTER_RUNTIME_DIR=/tmp/jupyter-runtime \
    MPLCONFIGDIR=/tmp/matplotlib \
    PIP_INDEX_URL=http://studio-edge:8100/pypi/simple/ \
    PIP_TRUSTED_HOST=studio-edge \
    OPENAI_BASE_URL=http://studio-edge:8100/api/gateway/v1

USER student
WORKDIR /home/student

CMD ["sh", "/opt/reva/start-notebook.sh"]
