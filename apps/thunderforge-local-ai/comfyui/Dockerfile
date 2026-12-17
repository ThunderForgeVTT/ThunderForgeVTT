# syntax=docker/dockerfile:1
#
# ComfyUI for the local AI suite (spec 112): a pinned release, no custom
# nodes, on an NVIDIA CUDA runtime. Models are not in the image: they are
# bind-mounted at /opt/ComfyUI/models (scripts/local-ai-fetch-models.sh
# fetches them into ./models).
#
# compose.local-ai.yml publishes the port on 127.0.0.1 only. Never publish it
# further: ComfyUI's API runs any installed node.

ARG COMFYUI_VERSION=v0.49.2
ARG CUDA_IMAGE=nvidia/cuda:12.8.1-cudnn-runtime-ubuntu24.04
ARG TORCH_INDEX=https://download.pytorch.org/whl/cu128

# --- ComfyUI and its Python dependencies, in a venv --------------------------
FROM ${CUDA_IMAGE} AS builder
ARG COMFYUI_VERSION
ARG TORCH_INDEX

RUN apt-get update \
  && apt-get install --no-install-recommends --yes \
  ca-certificates git python3 python3-venv python3-pip \
  && rm -rf /var/lib/apt/lists/*

RUN git clone --depth 1 --branch "${COMFYUI_VERSION}" \
  https://github.com/comfyanonymous/ComfyUI.git /opt/ComfyUI \
  && rm -rf /opt/ComfyUI/.git

RUN python3 -m venv /opt/venv
ENV PATH=/opt/venv/bin:$PATH
RUN --mount=type=cache,target=/root/.cache/pip \
  pip install --upgrade pip \
  && pip install torch torchvision torchaudio --index-url "${TORCH_INDEX}" \
  && pip install -r /opt/ComfyUI/requirements.txt

# --- what runs ---------------------------------------------------------------
FROM ${CUDA_IMAGE} AS runtime

RUN apt-get update \
  && apt-get install --no-install-recommends --yes \
  ca-certificates curl python3 libgl1 libglib2.0-0 \
  && rm -rf /var/lib/apt/lists/* \
  && useradd --system --uid 10001 --home-dir /opt/ComfyUI --shell /usr/sbin/nologin comfy

COPY --from=builder /opt/venv /opt/venv
COPY --from=builder --chown=comfy:comfy /opt/ComfyUI /opt/ComfyUI
ENV PATH=/opt/venv/bin:$PATH

WORKDIR /opt/ComfyUI
USER comfy
EXPOSE 8188

HEALTHCHECK --interval=10s --timeout=3s --start-period=120s --retries=6 \
  CMD curl -fsS http://127.0.0.1:8188/system_stats >/dev/null || exit 1

# 0.0.0.0 inside the container, so the worker reaches it on the compose
# network; the host sees it only on 127.0.0.1 (compose.local-ai.yml).
CMD ["python3", "main.py", "--listen", "0.0.0.0", "--port", "8188"]
