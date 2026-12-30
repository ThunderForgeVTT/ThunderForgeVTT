# stable-diffusion.cpp's server for the local AI suite (spec 129, ADR-129).
#
# The project's own CUDA image, pinned by digest: revision
# c023fcaf56825829abe4a97f1bcb44597c257268, MIT licence. It is a finished
# image, so there is nothing to build here and no builder stage. The model
# files are never in it: compose.local-ai.yml mounts ./models.
FROM ghcr.io/leejet/stable-diffusion.cpp@sha256:1651162bfcaae4d80114145500658ecd073666bb4c0da0f78a80f9261a27e720

# The image has no curl; bash can ask on its own.
COPY healthcheck.sh /usr/local/bin/healthcheck.sh

# It reads the models and answers HTTP: it needs no root.
USER nobody
EXPOSE 8080
HEALTHCHECK --interval=10s --timeout=5s --start-period=180s --retries=6 \
  CMD ["bash", "/usr/local/bin/healthcheck.sh"]

# FLUX.2 [klein] 4B. The parts wait in main memory and move to the card in
# turn, so the text encoder and the painter need not fit on it together.
ENTRYPOINT ["/sd-server"]
CMD ["--diffusion-model", "/models/diffusion_models/flux-2-klein-4b-Q8_0.gguf", \
     "--vae", "/models/vae/flux2-klein-vae.safetensors", \
     "--llm", "/models/text_encoders/Qwen3-4B-Q8_0.gguf", \
     "--listen-ip", "0.0.0.0", "--listen-port", "8080", \
     "--offload-to-cpu", "--mmap", "--attn-type", "off,diffusion=flash"]
