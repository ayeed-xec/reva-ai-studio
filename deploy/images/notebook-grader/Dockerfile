FROM python:3.12-slim@sha256:5b5fe805d367f8f5a359ded6ab2652b7f9a206453ee6ee789c0045ba6ec15016

ENV PIP_NO_CACHE_DIR=1 \
    PIP_DISABLE_PIP_VERSION_CHECK=1 \
    PYTHONDONTWRITEBYTECODE=1 \
    HOME=/tmp \
    MPLCONFIGDIR=/tmp/matplotlib

RUN pip install --index-url https://download.pytorch.org/whl/cpu torch==2.15.0

RUN pip install \
    nbformat==5.11.1 \
    nbclient==0.11.0 \
    ipykernel==7.4.0 \
    numpy==2.5.5 \
    pandas==3.1.2 \
    scikit-learn==1.9.1 \
    opencv-python-headless==5.1.0.95 \
    matplotlib==3.11.2

USER 65534:65534
WORKDIR /tmp
