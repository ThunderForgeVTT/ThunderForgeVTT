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

The default model can also paint from pictures you already approved, so the
same character looks like themselves every time. See
[Keeping a character the same](#keeping-a-character-the-same).

Everyone who sees a generated picture sees that it was generated. Whoever
may edit what it belongs to can also see how it was made: the description,
the model, the seed, and who asked.

## What you need

- An NVIDIA graphics card. The suite is sized for and tested on one with
  **24 GB** of video memory (an RTX 3090, 3090 Ti, 4090 or 5090, for
  example).
- Its driver, and Docker:
  - **Linux**: Docker and the
    [NVIDIA Container Toolkit](https://docs.nvidia.com/datacenter/cloud-native/container-toolkit/latest/install-guide.html).
  - **Windows**: Docker Desktop with the WSL 2 backend, which passes the GPU
    through.
- About 9 GB of free disk for the default model, and room for the image
  server's build.
- **System memory.** The model's parts wait in main memory and move to the
  card in turn, about 9 GB in all. The suite is tested on a machine with
  32 GB.
- A copy of the ThunderForge repository (`git clone`), which holds the
  suite.

## Setting it up

From the repository's folder:

1. **Fetch the model.** The script prints the model's licence first, then
   downloads it from its publishers, resuming if interrupted, and checks
   every file against the checksum we recorded. The default needs no account:

   ```sh
   scripts/local-ai-fetch-models.sh
   ```

   The files never come from a mirror. If a file does not match, it is
   deleted and the script says so; run it again.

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

   The worker's log says `connected as desktop (FLUX.2 [klein] 4B)`, and
   **Profile → Connections** shows the generator as connected.

The first build takes a while: it compiles the image server
([stable-diffusion.cpp](https://github.com/leejet/stable-diffusion.cpp)) for
your card. After that, starting is quick.

### Updating from the older suite

Earlier versions of the suite painted with FLUX.1 [schnell] through ComfyUI.
Your key, your shares and your pictures all carry over; only the image
server and the model change.

```sh
docker compose -f compose.local-ai.yml down
git pull
scripts/local-ai-fetch-models.sh
docker compose -f compose.local-ai.yml up -d --build
```

Run `down` before `git pull`, so the old image server lets go of your
graphics card. If you already pulled, `docker compose -f
compose.local-ai.yml --profile comfyui down` stops it. If your `.env` sets
`IMAGEGEN_MODEL_LABEL` or `IMAGEGEN_NEGATIVE_PROMPT` for the old model,
take those lines out.

A suite you have not updated keeps making pictures. It just cannot paint
from reference pictures. To stay with ComfyUI after updating, see
[ComfyUI instead](#comfyui-instead).

**The old model files are still there.** Neither the update nor the script
deletes them. Once the new model works and you do not want ComfyUI back,
you can remove them from the repository's folder:

```sh
rm models/checkpoints/flux1-schnell-fp8.safetensors        # about 17 GB
# and, if you had fetched Qwen-Image, about 30 GB more:
rm models/diffusion_models/qwen_image_fp8_e4m3fn.safetensors
rm models/text_encoders/qwen_2.5_vl_7b_fp8_scaled.safetensors
rm models/vae/qwen_image_vae.safetensors
```

### After a reboot

The suite does not start again on its own after your computer restarts.
Start it with the same `up -d` command, or add
`RESTART_POLICY=unless-stopped` to the `.env` if you want it to.

### Checking it

```sh
docker compose -f compose.local-ai.yml run --rm worker check
```

It checks that the image server answers and that your instance knows your
key, and says what is wrong if something is not. When all is well it also
says whether the model uses "leave out" text and reference pictures.

### Without Docker

If you already run an image server, run the worker on its own against it.
For stable-diffusion.cpp's `sd-server`, started with the FLUX.2 [klein]
files the script fetched:

```sh
cargo run --release -p thunderforge-local-ai -- run \
  --server https://your-instance.example \
  --key-file path/to/key \
  --sd-server http://127.0.0.1:8080
```

For ComfyUI, with the model file where your ComfyUI finds checkpoints:

```sh
cargo run --release -p thunderforge-local-ai -- run \
  --server https://your-instance.example \
  --key-file path/to/key \
  --backend comfyui \
  --comfyui http://127.0.0.1:8188 \
  --workflow apps/thunderforge-local-ai/workflows/flux1-schnell-fp8.api.json
```

`check` instead of `run` tests the setup and exits.

## Stopping and disconnecting

- `docker compose -f compose.local-ai.yml down` stops the suite. While it is
  stopped, **Generate** says to connect your local AI suite.
- **Disconnect** beside a generator in **Profile → Connections** cuts it off
  at once: the worker stops, and a picture it was making is abandoned.

## Keeping a character the same

Ask twice for "a tall woman in dented silver plate" and you get two
different women. A **reference picture** fixes that: approve one picture of
how someone or somewhere looks, and later pictures are painted from it. Your
instance's operator switches this on separately (Admin → Image generation →
**Consistent pictures**).

**A character's reference sheet.** On the character's edit page, under
**Reference sheet**:

1. Describe how they look in a few words, and answer whether the character
   is a woman, a man or something else. For something else you can add your
   own words, such as "a brass construct".
2. Choose **Draw** to have your suite make one, or upload a picture you
   already have. If the character has a portrait, you can start from it.
   **Clothes and pose** is optional: say what they wear and how they stand.
   Leave places and scenes for later pictures, because whatever is on the
   sheet comes back in them.
3. Look at the result, and approve it with **Approve as reference**. Nothing
   is painted from it before that. If it doesn't clearly look like the
   answer you gave, draw it again before you approve it: later pictures copy
   the sheet, so they will be just as unclear.

Your answer is said in the sheet and in every later picture of that
character, so you don't have to repeat it. You can change it later without
drawing a new sheet. A sheet from before this question says "Not answered
yet": answer it and save, and the next pictures use it.

From then on, generating a picture of that character starts with their sheet
chosen. Take it off for one picture if you want something different.

**A location's views.** A lore entry that is a location can keep up to 12
views, each with a name and its own words: "the gate at dusk", "the great
hall". Draw or upload a picture for each, and choose one when you make a
picture set there.

**Several at once.** One picture can use up to three characters and one
view: a party at the gate, for example.

Good to know:

- Only people who may change a character or a place see its reference
  pictures, or can use them. Players are told nothing about them.
- If a picture was painted from something its viewers cannot see, such as a
  hidden character, you are asked before it is put in place.
- Replacing a sheet leaves the pictures already made from the old one as
  they are. Removing it deletes the picture. A finished picture's record
  still says a reference was used.
- Your generator has to be able to do it. **Connections** says so beside
  each one: "Can paint from reference pictures". The default can; ComfyUI
  cannot. If yours cannot, the Generate dialog offers to go on without.

Reference pictures bring the results close, not identical. Look before you
use one. A trait that a model ties to one gender can still win over your
answer: a bearded dwarf woman may come out as a man. Drawing the sheet again,
or uploading a picture you like, is the way around it.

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
it to draw the picture, and the member is told so before asking. The same
goes for **reference pictures** a member paints from: your computer receives
them, the member is told so first, and a request waiting for you says how
many it comes with, not what they show. If you run ComfyUI, it keeps a
history of what it was asked; clear it if you want none kept.

The world's Game Master can stop any share with their world, and can
switch sharing off for the world on its **Connections** page. Either way
you are told. While sharing is off there, the world cannot be chosen.

## Your privacy

- Your descriptions, reference pictures and finished pictures travel only between your computer and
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
- The default image server is reachable only by the worker beside it.
- If you run ComfyUI, keep its page on your own machine. The suite publishes it on
  `127.0.0.1:8188`, which only your computer can reach. Never publish that
  port further: ComfyUI will run anything sent to it.

## Models and their licences

The project never hands out model files: the fetch script downloads them
from their publishers, under the publishers' licences. Read the licence the
script prints before you use the pictures.

| Model | Licence | Reference pictures | In the suite |
|---|---|---|---|
| FLUX.2 [klein] 4B | Apache 2.0 | Yes | **The default.** Seconds per picture on a 24 GB card. |
| FLUX.1 [schnell] fp8 | Apache 2.0 | No | With ComfyUI. The earlier default. |
| Qwen-Image fp8 | Apache 2.0 | No | With ComfyUI. Better lettering and closer reading of the description; slower, and tight on 24 GB. |
| FLUX.1 / FLUX.2 [dev] | FLUX Non-Commercial License | | Not offered: non-commercial only. |
| Stable Diffusion 3.5 | Stability Community License | | Not offered: free only under a revenue cap. |

### ComfyUI instead

ComfyUI still works, with one of the workflows we ship or one of your own.
It makes pictures without reference pictures.

1. Fetch its model. FLUX.1 [schnell] (about 17 GB) is free but gated: accept
   its terms at
   [black-forest-labs/FLUX.1-schnell](https://huggingface.co/black-forest-labs/FLUX.1-schnell)
   while signed in to Hugging Face, then make a read token under your
   account's settings, or log in once with `hf auth login`:

   ```sh
   HF_TOKEN=hf_... scripts/local-ai-fetch-models.sh flux1-schnell-fp8
   ```

   The token is sent only to huggingface.co.

2. Add to the `.env`:

   ```sh
   COMPOSE_PROFILES=comfyui
   IMAGEGEN_BACKEND=comfyui
   ```

3. Stop what is running, and start only the parts it needs, so the other
   image server stays off your card:

   ```sh
   docker compose -f compose.local-ai.yml down
   docker compose -f compose.local-ai.yml up -d --build comfyui worker
   ```

For Qwen-Image, fetch `qwen-image-fp8` instead (about 30 GB, no account
needed), and add these to the `.env` too:

```sh
IMAGEGEN_WORKFLOW=workflows/qwen-image-fp8.api.json
IMAGEGEN_MODEL_LABEL=Qwen-Image fp8
```

The model name a picture's record shows is what your worker reports.

### Leaving things out

Some models can be told what to leave out of a picture; others cannot.
FLUX.2 [klein], the default, cannot, and neither can FLUX.1 [schnell]: they
draw everything they are told, so writing "no beard" can add a beard.
Qwen-Image can. The suite reports which yours is, and **Profile → Connections** shows it beside the model
("Leave out: used" or "not used"). When yours cannot, the Generate dialog
has no "Leave out" field, and gives tips instead: describe what should be
in the picture, and use framing ("close-up portrait, cropped at the
shoulders") to keep things out of view.

If you run a ComfyUI workflow of your own, say which it is in the `.env`:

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
| "Cannot paint from reference pictures" beside your generator | It runs ComfyUI. Switch to the default to use reference pictures. |
| "Has not said whether it can paint from reference pictures" | The suite is an older version. [Update it](#updating-from-the-older-suite). |
| The fetch script says the model is gated | Accept FLUX.1 [schnell]'s terms at huggingface.co/black-forest-labs/FLUX.1-schnell, then set `HF_TOKEN` or run `hf auth login`, and run the script again. |
| The worker cannot reach the server | It retries on its own and says so once; check `THUNDERFORGE_URL`. |

## Running your own instance

Image generation is off until an administrator switches on
`feature.image_generation` (see
[Running your own instance](running-your-own-instance.md)). The instance
never runs a generator itself, and needs no graphics card: each person who
wants pictures runs their own suite. Reference pictures have a switch of
their own, `feature.picture_references`, also off to begin with.
