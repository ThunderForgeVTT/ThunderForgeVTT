# The local AI suite

ThunderForge's local AI suite runs on your own computer, on your own graphics
card, and does work for your ThunderForge profile. Today it does one thing:
it makes pictures. Describe a character's portrait, a lore entry's cover, a
world's header or a scene's backdrop, and your own machine draws it.

Nothing is drawn on anyone else's machine, and nobody else's requests ever
reach yours. If your suite is not running, ThunderForge says so and makes
nothing.

A picture helps a person tell their story. It does not run the game: the
people at the table do that, and a Game Master is always a person.

## How it works

1. You run the suite on your computer. It connects out to your ThunderForge
   instance; nothing needs to reach in, so it works behind a home router.
2. In ThunderForge you press **Generate** beside an image's **Upload**,
   describe the picture, and wait a few seconds.
3. Your suite makes it and sends it back. You see it first: **Use this**
   puts it in place, **Try again** makes another, **Discard** throws it away.
   Nothing changes until you choose **Use this**.
4. A picture you have not used is kept for 24 hours, then deleted.

An assistant you have connected (see [AI assistants](ai-assistants.md)) can
ask for pictures the same way, on your suite, for things you may already
change.

Everyone who sees a generated picture sees that it was generated. Whoever
may edit what it belongs to can also see how it was made: the description,
the model, the seed, and who asked.

## What you need

- An NVIDIA graphics card. The default model wants **24 GB** of video memory
  (an RTX 3090, 3090 Ti, 4090 or 5090, for example).
- Its driver, and Docker:
  - **Linux**: Docker and the
    [NVIDIA Container Toolkit](https://docs.nvidia.com/datacenter/cloud-native/container-toolkit/latest/install-guide.html).
  - **Windows**: Docker Desktop with the WSL 2 backend, which passes the GPU
    through.
- About 20 GB of free disk for the default model.
- **System memory.** ComfyUI's fp8 checkpoint runs the default on a machine
  with 32 GB of RAM: it encodes your description first, lets the text
  encoders go, then loads the image model at 8 bits. The full-precision
  (bf16) FLUX.1 model and its T5 text encoder do not fit in 32 GB of RAM at
  once, which is one reason the suite ships the fp8 checkpoint.
- **A Hugging Face account** that has accepted FLUX.1 [schnell]'s terms. The
  model is gated: open
  [black-forest-labs/FLUX.1-schnell](https://huggingface.co/black-forest-labs/FLUX.1-schnell),
  accept its terms while signed in, then make a read token under your
  account's settings.
- A copy of the ThunderForge repository (`git clone`), which holds the
  suite.

## Setting it up

From the repository's folder:

1. **Fetch the model.** The script prints the model's licence first, then
   downloads it from its publisher, resuming if interrupted, and checks every
   file against the checksum we recorded. FLUX.1 [schnell] is gated, so give
   the script your Hugging Face token, or log in once with Hugging Face's own
   tool and the script uses that:

   ```sh
   HF_TOKEN=hf_... scripts/local-ai-fetch-models.sh flux1-schnell-fp8
   # or: hf auth login, then
   scripts/local-ai-fetch-models.sh flux1-schnell-fp8
   ```

   Without a token, or when Hugging Face refuses (the terms are not accepted
   yet), the script stops with one line saying where to accept them. The
   token is sent only to huggingface.co. The files always come from the
   publisher, never from a mirror.

   If a file does not match, it is deleted and the script says so; run it
   again.

2. **Connect a generator.** In ThunderForge, choose **Connections** in the
   header's **Menu** (or go to `/settings/connections#local-ai`). Under
   **AI worker → Local AI suites → Connect a generator** (the **Make a key**
   button at the top of the section takes you there), name it (say, `desktop`) and
   copy the key.
   It is shown once.

3. **Tell the suite where to go.** Beside `compose.local-ai.yml`, make a file
   named `.env` (never commit it):

   ```sh
   THUNDERFORGE_URL=https://your-instance.example
   THUNDERFORGE_LOCAL_AI_KEY=tfai_...
   ```

4. **Start it:**

   ```sh
   docker compose -f compose.local-ai.yml up -d --build
   docker compose -f compose.local-ai.yml logs worker
   ```

   The worker's log says `connected as desktop (FLUX.1 [schnell] fp8)`, and
   **Profile → Connections** shows the generator as connected.

The first build takes a while: it downloads ComfyUI and its Python
libraries. After that, starting is quick.

### After a reboot

The suite does not start again on its own after your computer restarts.
Start it with the same `up -d` command, or add
`RESTART_POLICY=unless-stopped` to the `.env` if you want it to.

### Checking it

```sh
docker compose -f compose.local-ai.yml run --rm worker check
```

It checks that ComfyUI answers, the workflow loads and the server knows your
key, and says what is wrong if something is not.

### Without Docker

If you already run ComfyUI, run the worker on its own against it:

```sh
cargo run --release -p thunderforge-local-ai -- run \
  --server https://your-instance.example \
  --key tfai_... \
  --comfyui http://127.0.0.1:8188 \
  --workflow apps/thunderforge-local-ai/workflows/flux1-schnell-fp8.api.json
```

`check` instead of `run` tests the setup and exits. Put the model file where
your ComfyUI finds checkpoints.

## Stopping and disconnecting

- `docker compose -f compose.local-ai.yml down` stops the suite. While it is
  stopped, **Generate** says to connect your local AI suite.
- **Disconnect** beside a generator in **Profile → Connections** cuts it off
  at once: the worker stops, and a picture it was making is abandoned.

## Sharing your generator with a world

You can let the other members of a world you belong to make pictures on
your generator, without giving them your key. In **Profile → Connections →
Local AI suites**, choose **Share with a world** beside the generator, pick
the world and set your rules:

- **Run at once**, or **Wait for my approval**. Waiting requests appear
  under **Waiting for you** on your Connections page, and you get a notice.
  You see the member's description there, and only there, while it waits;
  approve it or decline it with a reason they will see. One left for a day
  lapses.
- **A daily limit** per member, counted over the last 24 hours. Declined,
  lapsed and stopped requests do not count. Your own pictures never do.
- **What they may ask for**: their own characters' portraits and tokens
  only, or anything they could upload a picture to themselves.
- **My own pictures go first**: yours are made before anyone's queued
  request. Members take turns among themselves.

Beside each share you can **Pause** it (new requests are refused, queued
ones still run), **Edit** its rules, or **Stop sharing**: requests not yet
started end, and their askers are told. A picture being made finishes.
Disconnecting the generator, leaving the world or deleting your account
stops every share it had.

What a member sees: which generator it is, whether it is online, paused or
at their limit, and its rules. What you see: who asked and how each request
ended, never the picture, and never the description unless it waits for
you. **Your computer does receive the description**: your generator needs
it to draw the picture, and the member is told so before asking. ComfyUI
keeps a history of what it was asked; clear it if you want none kept.

The world's Game Master can stop any share with their world, and can
switch sharing off for the world on its **Connections** page. Either way
you are told. While sharing is off there, the world cannot be chosen.

## Your privacy

- Your descriptions and the pictures travel only between your computer and
  your ThunderForge instance.
- A request goes only to your own generator, never to someone else's, and
  nobody else's requests reach yours, unless a generator is shared with
  your world (see above) and you choose it.
- Administrators see how many pictures were made, not who asked or what
  for. If someone reports a picture you made (anyone who sees a generated
  picture can, from its **Generated** mark), an administrator handling the
  report may read the description you gave for it, and you are told when
  they do, on your **Account standing** page.
- The suite sends no telemetry of its own. The instance counts how each
  request ended (finished, failed, cancelled), as it counts everything else
  it does.
- Keep ComfyUI's page on your own machine. The suite publishes it on
  `127.0.0.1:8188`, which only your computer can reach. Never publish that
  port further: ComfyUI will run anything sent to it.

## Models and their licences

The project never hands out model files: the fetch script downloads them
from their publishers, under the publishers' licences. Read the licence the
script prints before you use the pictures.

| Model | Licence | Video memory | In the suite |
|---|---|---|---|
| FLUX.1 [schnell] fp8 | Apache 2.0 | 24 GB | **The default.** Seconds per picture. |
| Qwen-Image fp8 | Apache 2.0 | 24 GB, tight | A swap for better lettering and closer reading of the description; slower. |
| FLUX.1 / FLUX.2 [dev] | FLUX Non-Commercial License | | Not a default: non-commercial only. |
| Stable Diffusion 3.5 | Stability Community License | | Not a default: free only under a revenue cap. |

To use Qwen-Image instead:

```sh
scripts/local-ai-fetch-models.sh qwen-image-fp8
```

then add to the `.env` and restart the worker:

```sh
IMAGEGEN_WORKFLOW=workflows/qwen-image-fp8.api.json
IMAGEGEN_MODEL_LABEL=Qwen-Image fp8
```

The model name a picture's record shows is what your worker reports.

### Leaving things out

Some models can be told what to leave out of a picture; others cannot.
FLUX.1 [schnell], the default, cannot: it draws every thing it is told,
so writing "no beard" can add a beard. Qwen-Image can. Each workflow the
suite ships says which it is, and **Profile → Connections** shows it beside the model
("Leave out: used" or "not used"). When yours cannot, the Generate dialog
has no "Leave out" field, and gives tips instead: describe what should be
in the picture, and use framing ("close-up portrait, cropped at the
shoulders") to keep things out of view.

If you run a workflow of your own, say which it is in the `.env`:

```sh
IMAGEGEN_NEGATIVE_PROMPT=honoured   # or ignored
```

Or add `"_thunderforge": { "negativePrompt": "honoured" }` at the top of the
workflow file, as the shipped ones do. A worker that says nothing shows
"Leave out: not reported", and the field is offered with a note that it may
be ignored.

## When something goes wrong

| What you see | What to do |
|---|---|
| **Generate** is greyed out: "Connect your local AI suite" | Start the suite, and check its log for `connected as`. |
| The worker's log says the key was refused | The key was revoked or mistyped. Connect a new generator and put its key in `.env`. |
| The worker's log says image generation is switched off | The instance's operator has it off. The worker waits and tries again each minute. |
| A picture fails with "ran out of GPU memory" | Close other programs using the graphics card, or use the default model. |
| The fetch script says the model is gated | Accept FLUX.1 [schnell]'s terms at huggingface.co/black-forest-labs/FLUX.1-schnell, then set `HF_TOKEN` or run `hf auth login`, and run the script again. |
| The worker cannot reach the server | It retries on its own and says so once; check `THUNDERFORGE_URL`. |

## Running your own instance

Image generation is off until an administrator switches on
`feature.image_generation` (see
[Running your own instance](running-your-own-instance.md)). The instance
never runs a generator itself, and needs no graphics card: each person who
wants pictures runs their own suite.
