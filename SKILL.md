---
name: character-forge
description: Build a rigged, speaking 3D character from one image with an AI agent. Each stage ends with automatic checks, a review by a different model, and a human decision on a review board. Use it when someone asks to turn a character drawing into a 3D model, rig it, animate it, or make it talk.
---

# character-forge

You are an AI agent (Claude Code, Codex, or similar). This file tells you how to run the workflow.
A person makes the final decision at the end of every stage. You do not skip that decision.

## Rules

1. Do one stage at a time. After each stage, build the review board and stop.
2. Continue only after the person gives you `decisions.json`. An `approve` opens the next stage. A `reject` means: redo this stage, and use the note as the instruction. A `hold` means: do nothing for this stage and ask the person.
3. Ask before each paid call (Tripo3D, image generation, voice generation). State the service, the number of calls, and the cost if you know it. Do not reuse an earlier approval for a new call.
4. Never write an API key into a file, a log, or `stages.json`. Read keys from environment variables only.
5. Use only art that the person owns or has the right to use. If the character belongs to a company (a film, a game), tell the person before you start.
6. The files in `examples/voidy/` show an example result only. Never use them as input, and never copy them into a run.
7. A check that passes proves only what the check measures. Write what you did not check in the stage's `ask` text.
8. Read `docs/LESSONS.md` before stage 3. Most failures there happen in motion, not at rest.

## Stages

```
1 concept → 2 views → 3 mesh → 4 cleanup → 5 rig → 6 motion → 7 speech → 8 deliver
```

| # | Stage | Do | Tool choices (pick what the person has) | Checks before review |
|---|---|---|---|---|
| 1 | concept | Get the person's character sheet: one front image, or a sheet with front, side, and back views, on a plain background. If the sheet already has matching views, skip stage 2. | The person's own art, or an image model if approved | The whole character is visible. The person owns the art or has the right to use it. |
| 2 | views | Make front, left, right, and back views that match the concept. | An image model (Gemini image, GPT image), or the person draws them | Same proportions and colors in all four views. Show them side by side. |
| 3 | mesh | Make a 3D mesh from the views. | Tripo3D (image to 3D, part generation), another image-to-3D service, or Blender by hand | `python3 checks/glb_inspect.py MODEL.glb --max-tris 200000` |
| 4 | cleanup | Split parts that must move (jaw, eyelids, arms). Reduce faces. Unfold UVs. Bake textures. | Blender. SAM 2.1 masks can split a part that the generator kept as one piece. | Render front and side with the same camera. No holes, no floating pieces (LESSONS 1–3). Bake large textures in tiles (LESSONS 12). |
| 5 | rig | Add bones and face shapes (smile, blink, mouth open). | Blender | `glb_inspect.py --need-skin --need-morphs` |
| 6 | motion | Animate idle, wave, and expressions. | Blender. A physics engine (MuJoCo) if hard parts touch each other. | `blender -b --python-exit-code 1 -P checks/pose_sweep.py -- MODEL.glb OUT/` and put the `extreme_frame` render in the stage media (LESSONS 4–7). |
| 7 | speech | Make the voice and drive the mouth from it. | Any voice the person has the right to use. A local TTS, or a voice model if approved. | The spoken text matches the script (LESSONS 10). Closed-mouth sounds close the lips (LESSONS 9). |
| 8 | deliver | Export GLB and video. Write what was and was not checked. | Blender, ffmpeg | All decisions are `approve`. |

## After each stage

1. Put the stage's images or videos in `RUN/media/`.
2. Add or update the stage in `RUN/stages.json`. Use `examples/voidy/stages.json` as the format. Write a short `ask`: the question the person must answer by looking.
3. Ask the critic for a review if it is installed (see `critic/README.md`). Put its verdict in the stage's `critic` field. The critic must be a different model family from you.
4. Run `python3 review/make_board.py RUN/stages.json`. It writes `RUN/board.html`.
5. Tell the person: "Open RUN/board.html, decide, press 결정 내보내기, and put decisions.json in RUN/." Then stop.

## When the person returns

1. Read `RUN/decisions.json`. If it is missing, ask for it. Do not guess the decision.
2. For each `reject`, redo the stage with the note. Keep the old media in `RUN/media/old/` so the person can compare.
3. Rebuild the board with the new media. Stop again.

## Why this order

This workflow comes from building a hard character first: a metal robot face with sliding armor plates.
Two-dimensional animation, face animation models, and video generation models all failed for different reasons (see `docs/TOOLS.md`).
The 3D path worked, but many results looked right at rest and broke in motion.
The checks in this repository come from those failures.
The second character, a fur doll, went through the same stages without changing the workflow. It still failed twice, and the existing checks caught both failures.
