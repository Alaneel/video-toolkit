<div align="center">

<img src="assets/readme/logo.svg" width="84" height="84" alt="Video Toolkit logo">

# Video Toolkit

**Local-first media, PDF, subtitle and document tools — plus a Video Agent you stay in control of.**

[![CI](https://github.com/Alaneel/video-toolkit/actions/workflows/ci.yml/badge.svg?branch=master)](https://github.com/Alaneel/video-toolkit/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-5b5bd6.svg)](LICENSE)
[![Rust 1.87–1.99](https://img.shields.io/badge/rust-1.87%E2%80%931.99-111118.svg?logo=rust)](#quick-start)
![macOS · Windows · Linux](https://img.shields.io/badge/platform-macOS%20%C2%B7%20Windows%20%C2%B7%20Linux-6e6e7a.svg)
![Rust · egui · FFmpeg · MCP](https://img.shields.io/badge/built%20with-Rust%20%C2%B7%20egui%20%C2%B7%20FFmpeg%20%C2%B7%20MCP-6e6e7a.svg)

[Features](#features) · [Quick start](#quick-start) · [Video Agent](#video-agent) · [Docs](docs/file-toolkit-architecture.md) · [Releases](https://github.com/Alaneel/video-toolkit/releases)

</div>

<p align="center">
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/readme/convert-dark.png">
  <img src="assets/readme/convert-light.png" alt="The Convert page after converting three videos to MP4: each file row shows its verified output and size change, and the inspector holds the format tiles, destination and a result card (43.3 MB to 2.2 MB in total, verified)" width="100%">
</picture>
</p>

One native Rust app, one CLI and one MCP server, sharing the same typed workflow cores. Everything runs on your machine: no account, no upload, and every output is verified before it is marked ready. In the desktop, a <kbd>⌘K</kbd> command palette reaches every page, format and tool; the queue shows thumbnails, time left and how much each file grew or shrank; and the window follows your system's light or dark appearance.

## Features

| | | |
| --- | --- | --- |
| **🎞️ Media conversion**<br>13 video, audio and image targets, HEIC/HEIF input, thumbnails with resolution and duration, folder import and a verified, cancellable queue. | **📄 PDF tools**<br>Merge, split, compress, rotate, watermark, metadata, images and text — 9 operations. | **💬 Subtitles**<br>8 timed formats with shifting, FPS conversion and tag cleanup. |
| **📝 Documents**<br>Text, Markdown, HTML, Word, RTF, ODT, EPUB and PDF in; 6 targets out. | **⬇️ Downloads**<br>Direct files via curl, media links via yt-dlp — only when you ask. | **✂️ Editors**<br>Clip ranges, make GIFs, transparent GIF backgrounds, split and merge. |
| **🤖 Video Agent**<br>Model-proposed rough cuts with human review and exact-plan approval. | **🧰 Automation**<br>Batches, reusable profiles, local plugins, a JSON CLI and an MCP server. | **🛡️ Safe by default**<br>Originals untouched, outputs decoded and checked, nothing overwritten. |

<p align="center">
  <img src="assets/readme/tour.gif" alt="A short tour: the command palette finds Convert to MP4, three videos convert and verify in the queue with time left and size savings, then the same view in dark mode and the Video Agent's sampled evidence frames" width="100%">
  <br><sub>A real conversion, recorded from the app; the GIF itself was made with Video Toolkit's own <code>gif-converter</code>. Footage in the screenshots and tour: Big Buck Bunny, (c) copyright 2008, Blender Foundation / www.bigbuckbunny.org, <a href="https://creativecommons.org/licenses/by/3.0/">CC BY 3.0</a>; trimmed and re-encoded.</sub>
</p>

<table>
  <tr>
    <td width="50%">
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/readme/palette-dark.png">
  <img src="assets/readme/palette-light.png" alt="The command palette searching for image: matching tools and output formats with the matched letters highlighted">
</picture>
<br><sub><b>Command palette</b> — <kbd>⌘K</kbd> to any page, format, tool or action.</sub></td>
    <td width="50%">
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/readme/tools-dark.png">
  <img src="assets/readme/tools-light.png" alt="The Tools library: five video editors and four file studios as cards, with a search shortcut">
</picture>
<br><sub><b>Tools</b> — video editors and PDF, subtitle, document and download studios in one library.</sub></td>
  </tr>
  <tr>
    <td width="50%">
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/readme/editors-dark.png">
  <img src="assets/readme/editors-light.png" alt="The Split video editor: a 1920×1080 source with its five slices marked, and format, prefix and destination in the inspector">
</picture>
<br><sub><b>Editors</b> — one frame for clip, GIF, transparency, split and merge: source on the left, settings and the action on the right.</sub></td>
    <td width="50%">
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/readme/agent-review-dark.png">
  <img src="assets/readme/agent-review-light.png" alt="Video Agent human-review step with the budget sidebar and clip editor">
</picture>
<br><sub><b>Video Agent</b> — review, trim and approve the exact cut before export.</sub></td>
  </tr>
</table>

## Quick start

Requires **Rust 1.87–1.99** (Rust 1.100 cannot yet compile the macOS windowing dependency; `rustup install 1.99.0` and `cargo +1.99.0 …` if needed), plus FFmpeg/ffprobe. ImageMagick 7 handles images.

```sh
brew install ffmpeg imagemagick ghostscript   # macOS; see the full guide for Linux/Windows
./scripts/setup-file-workflows.sh             # private Python runtime for PDF, Pandoc and yt-dlp
cargo build --locked --release
./target/release/video-toolkit                # open the desktop app
./target/release/video-toolkit open ~/Movies/*.mov   # …or open it with files loaded
```

Document → PDF also needs LibreOffice (on `PATH` or via `VIDEO_TOOLKIT_SOFFICE`).

In the desktop, drop files anywhere, or press <kbd>⌘K</kbd> to jump to any page, format, tool or action. Appearance can be set to System, Light or Dark in Settings.

<details>
<summary><b>Keyboard shortcuts</b></summary>

| Action | macOS | Windows and Linux |
| --- | --- | --- |
| Command palette: pages, formats, file tools, editors and actions | <kbd>⌘K</kbd> | <kbd>Ctrl</kbd>+<kbd>K</kbd> |
| Open the command palette from anywhere outside a text field | <kbd>/</kbd> | <kbd>/</kbd> |
| Add files | <kbd>⌘O</kbd> | <kbd>Ctrl</kbd>+<kbd>O</kbd> |
| Start converting (Convert page) | <kbd>⌘↵</kbd> | <kbd>Ctrl</kbd>+<kbd>Enter</kbd> |
| Convert, Tools, Video Agent, Batches, Profiles, Plugins | <kbd>⌘1</kbd>–<kbd>⌘6</kbd> | <kbd>Ctrl</kbd>+<kbd>1</kbd>–<kbd>6</kbd> |
| In the palette: move, open, close | <kbd>↑</kbd> <kbd>↓</kbd> or <kbd>Tab</kbd>, <kbd>↵</kbd>, <kbd>esc</kbd> | same |

The palette matches words in any order ("pdf merge" finds Merge PDFs) and lists recent commands first. On Windows and Linux <kbd>Ctrl</kbd>+<kbd>K</kbd> waits until no text field is focused, where it edits text.

</details>

<details>
<summary><b>CLI and MCP examples</b></summary>

```sh
./target/release/video-toolkit                     # desktop app
./target/release/video-toolkit doctor --json
./target/release/video-toolkit convert movie.mov --format mp4 --output movie.mp4
./target/release/video-toolkit convert one.wav two.wav --format flac --output-dir converted
./target/release/video-toolkit convert photo.png --format webp --output photo.webp --json
./target/release/video-toolkit workflows --json
./target/release/video-toolkit workflow pdf_merge first.pdf second.pdf --output-dir results
./target/release/video-toolkit workflow subtitle_convert captions.srt --output-dir results --options '{"format":"vtt"}'
./target/release/video-toolkit workflow document_convert notes.md --output-dir results --options '{"format":"docx"}'
./target/release/video-toolkit workflow download --output-dir results --options '{"url":"https://example.com/file.zip"}'
./target/release/video-toolkit mcp --root /absolute/path/to/media
```

</details>

<details>
<summary><b>What the desktop does, and its limits</b></summary>

The desktop groups Convert, Tools (the media editors plus the PDF, subtitle, document and download studios) and the Video Agent in one sidebar, with a file/folder drop zone, searchable presets and a separate queue. PDF, Subtitles, Documents and Downloads each have a parameter studio, background batch execution, per-job errors, cancellation and verified output links. Temporary files are cleaned on failure or cancellation; existing destinations are never overwritten. Media outputs are fully decoded, PDF page counts/structure are checked, and document containers are reopened before publication. A direct download preserves the downloaded bytes. Queues are currently sequential and in memory.

Document conversion preserves semantic text, headings, tables and supported local raster images, rather than original pagination or complex Word styling. Searchable PDF text can become Word/Markdown/HTML/EPUB; scanned PDFs need OCR elsewhere. Subtitle styles and animation become plain timed text. General natural-language file planning remains a future extension.

</details>

[Media conversion and MCP](docs/file-conversion.md) · [PDF/document workflows](docs/file-workflows.md) · [Subtitle workflows](docs/subtitle-workflows.md) · [URL downloads](docs/url-downloads.md) · [Architecture](docs/file-toolkit-architecture.md) · [Feature comparison](docs/feature-comparison.md)

## How the pieces fit

One binary serves three surfaces from the same typed cores, and every engine runs locally. The Video Agent is the only part that can reach a network service, and only with per-task consent.

```mermaid
flowchart LR
  subgraph surfaces [One binary]
    direction TB
    GUI["Desktop app<br/>egui"]
    CLI["CLI<br/>JSON output"]
    MCP["MCP server<br/>root-scoped"]
  end
  subgraph cores [Typed workflow cores]
    direction TB
    FC["file_conversion<br/>media, images, previews"]
    FW["file_workflows<br/>PDF, subtitles, documents, downloads"]
    ED["clipper, gif_converter,<br/>splitter, merger"]
    AU["batch_processing,<br/>profile_system, plugin_system"]
    VA["video_agent<br/>observe, plan, review, export"]
  end
  subgraph engines [Local engines]
    direction TB
    FF["FFmpeg / ffprobe"]
    IM["ImageMagick 7"]
    PY["Python runtime, Ghostscript,<br/>Pandoc, LibreOffice, yt-dlp, curl"]
  end
  GUI --> FC & FW & ED & AU & VA
  CLI --> FC & FW & ED & AU & VA
  MCP --> FC & FW
  FW --> FC
  FC --> FF & IM
  FW --> PY
  ED & AU & VA --> FF
  VA -. "consented JPEG samples" .-> API["OpenAI Responses (opt-in)"]
```

[File toolkit architecture](docs/file-toolkit-architecture.md) · [Crate layout](#architecture) · [Agent design](docs/video-agent.md)

## Video Agent

![Video Agent — from sampled frames to a cut you control](assets/video-agent/hero.svg)

A native Rust desktop workflow for timestamped observations, model-proposed clips, human editing and verified video export. Built on the existing **Video Toolkit** media engine.

`Rust` · `egui` · `FFmpeg` · `OpenAI Responses`

[Try the Agent](#try-the-agent) · [How it works](#how-it-works) · [Evidence & limits](#evidence-not-hype) · [Toolkit downloads](https://github.com/Alaneel/video-toolkit/releases/tag/v2.1.0)

**[Source preview r3](https://github.com/Alaneel/video-toolkit/releases/tag/agent-source-preview-20261018-r3) · `2.2.0-rc.1`.** Adds bounded preview-driven model revisions, explicit candidate adoption and recoverable feedback state. The earlier real Luna proposal reached a verified, playable **20-second MP4** after the user authorized removal of its first clip. Formal human semantic evaluation is still pending; [public Agent binaries remain gated](docs/video-agent.md#dependency-notices).

![Video Agent's native verified-output view after exporting the user-edited 20-second Luna selection](assets/video-agent/real-luna-verified-output.jpg)

[Watch the user-authorized 20-second edit](https://raw.githubusercontent.com/Alaneel/video-toolkit/master/assets/video-agent/luna-human-edited-20s.mp4) · [Inspect the evidence](docs/video-agent-evidence.json)

<sub>The user instructed removal of the draft's first clip; the development agent applied that edit and exact-revision confirmation in the native UI. The resulting four-clip MP4 was fully decoded and actually played in VLC. This is a development demonstration, not a continuous screen recording or a blind semantic evaluation. Footage: (c) copyright 2008, Blender Foundation / www.bigbuckbunny.org, [CC BY 3.0](https://creativecommons.org/licenses/by/3.0/); trimmed, concatenated and re-encoded.</sub>

## Try the Agent

From this candidate checkout, with **Rust 1.87–1.99**, FFmpeg and ffprobe installed; ffplay enables interval playback:

```sh
cargo build --locked --release
./target/release/video-toolkit agent
```

Choose local footage, describe the desired cut and generate a storyboard. Optionally transcribe speech locally with whisper.cpp (`brew install whisper-cpp`); each model is downloaded only after you consent to its exact size, and its checksum is verified. The **Manual workflow — no AI** path lets you explore editing and export without credentials. For model proposals, configure a private local API key and explicitly consent to sharing the sampled frames. Never put a key in this repository or a task file.

[Setup, credentials and platform requirements](docs/video-agent.md#run-the-desktop-application) · [Cloud-data boundary](docs/video-agent.md#use-the-native-workflow)

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/readme/agent-observe-dark.jpg">
  <img src="assets/readme/agent-observe-light.jpg" alt="The Video Agent's observed-frames step: sampled evidence frames, the cloud-consent boundary and the budget sidebar">
</picture>

<sub>Current interface with a local manual draft and zero model calls. Footage: (c) copyright 2008, Blender Foundation / www.bigbuckbunny.org, [CC BY 3.0](https://creativecommons.org/licenses/by/3.0/).</sub>

The first runtime-validated Agent target is **macOS Apple Silicon**. The legacy Toolkit's release matrix does not establish Agent support on other platforms. The default vision model is **GPT-6 Luna**; the [provider guide](docs/video-agent.md#configure-the-one-real-provider) documents its local estimates and the deprecated legacy-model option.

## How it works

```text
Local footage → Timestamped frames → Draft clip plan → Human review → Verified MP4
                    ↑                    │                 │
                    └─ Bounded follow-up ┘          Approve exact revision
```

- **Hear what is said, locally.** An optional whisper.cpp stage writes a transcript for each audio-bearing source, timed per word with whisper.cpp's DTW alignment. It runs on your machine, is checksum-bound to its model and source, and resumes or cancels like every other stage.
- **Clips cite what is said.** With consent that names transcript text, each proposed clip cites the exact words it is about. Local checks require those words to exist and to fall inside the clip, and review shows the quote beside the clip.
- **Cut by text.** Select words in a clip's transcript to set its in/out points, or delete a sentence to trim it. Cuts land on the source's frame grid, and an edited plan needs fresh approval before export.
- **Observe what is there.** The storyboard records actual decoded timestamps and image identities. Only consented JPEG samples and bounded task metadata go to OpenAI; source video, audio and local paths stay local.
- **Keep the model's authority small.** Planning can request an interval observation or propose clips; optional preview review can suggest an evidenced revision. Neither can approve a plan, export media, select filesystem paths or execute shell commands.
- **Make the cut yours.** Play source intervals, trim, delete, reorder or add human-selected clips. Approval is tied to the saved plan's digest; an edit requires fresh approval.
- **Finish with actual media.** Export H.264 MP4 at 30 fps as a 640×360 draft, 1920×1080, vertical 1080×1920 or square 1080×1080. Choose bars, centre crop or a blurred fill, and optionally burn in captions from an SRT/VTT file. Source audio is normalized to AAC or explicitly muted. Clip previews are renders through the export pipeline, byte-identical to the exported clip. Verify streams, duration and a full decode before treating the file as complete.

Sparse frames do not establish unseen events or audio understanding. This is a bounded rough-cut workflow, not a full timeline editor or source-quality passthrough.

## Engineering worth inspecting

| Concern | Concrete design | Start here |
| --- | --- | --- |
| Model-to-action boundary | Two planning tools and one separate preview-review tool; deterministic validation; human-only adoption and export approval | [Vision backend](crates/video_agent/src/vision.rs) · [Review contract](crates/video_agent/src/review.rs) |
| Local speech signal | Fixed `whisper-cli` invocation, consented and checksum-pinned model downloads, content-addressed resumable transcripts, deterministically validated word-span citations | [Transcript stage](crates/video_agent/src/transcript.rs) · [Speech guide](docs/video-agent.md#local-speech-transcription-optional) |
| Recoverable execution | Atomic task state, process locks, write-ahead records and verified shard reuse | [Store](crates/video_agent/src/store.rs) · [Execution](crates/video_agent/src/execution.rs) |
| Bounded local work | 1–4 frame-extraction workers, shared batch deadline and conservative interrupted-work accounting | [Batch coordinator](crates/video_agent/src/batch.rs) · [Budget semantics](docs/video-agent.md#state-cancellation-and-recovery) |
| Preview-driven revisions | Real rendered observations, typed model reviews, evidenced revisions and resumable bounded rounds; separate human adoption and approval | [Feedback guide](docs/video-agent-feedback.md) · [Orchestrator](crates/video_agent/src/smart_feedback.rs) |
| Inspectable evaluation | Frozen public inputs, uniform baseline, failure-preserving captures and randomized review copies | [Evaluation protocol](evals/video-agent/README.md) |
| Native product surface | One Rust workspace shares the GUI, CLI and FFmpeg policy | [Agent UI](crates/ui/src/agent_app.rs) · [Common media layer](crates/common) |

Recovery is at task stages and verified clip shards, not arbitrary encoder positions. Runtime limits are accounting/admission controls—not OS resource quotas. The [workflow guide](docs/video-agent.md) documents the exact failure and recovery boundaries.

The desktop and structured CLI now also support an optional feedback loop:

```text
Saved draft → FFmpeg preview → Actual output JPEGs → Model review → Evidenced revision
                                  ↑                                     │
                                  └──────── Bounded re-render ───────────┘
```

`smart-iterate` requires separate consent before sending rendered/source JPEGs and bounded task details. It shares the task's existing call, frame, token, cost and execution budgets; a run has at most three rounds. Model acceptance is a **sparse-image self-assessment**, not full-video understanding or a human score. Applying a candidate is a separate action; final export still requires approval of the new exact revision. The offline `iterate` command remains available for explicit, caller-supplied candidates without model calls.

[Usage, recovery and limits](docs/video-agent-feedback.md) · [CLI-Anything source study and design attribution](docs/cli-anything-study.md).

## Evidence, not hype

| Question | Current evidence |
| --- | --- |
| Does the local media workflow run? | The user-edited, model-origin 20-second MP4 passed full video/audio decode and actual playback; approval, plan and export identities match, and source bytes are unchanged. Separate manual walkthroughs and real FFmpeg tests cover other paths. |
| What ran on the real backend? | The earlier rabbit demonstration used **four GPT-6 Luna calls**. The new feedback loop used **five further review calls across two synthetic red/blue runs**: both rendered model revisions, but neither reached acceptance (no edit progress / response rejection). These failures are retained, not counted as successful autonomous cuts. |
| Is it better than uniform sampling? | **Not established.** Frozen tasks and a human-review rubric exist; semantic scores remain pending. |
| Can I download a public Agent release? | **Source preview only.** Build locally for review; unresolved dependency notice questions block public binary distribution. |

[20-second export evidence](docs/video-agent-evidence.json) · [Feedback run evidence](docs/smart-feedback-evidence.json) · [Authoritative evaluation status](evals/video-agent/results/status.json) · [Chinese audit & handoff](docs/video-agent-audit.zh-CN.md) · [Dependency notices](THIRD_PARTY_NOTICES.txt)

<details>
<summary>Inspect the original 25-second model draft, before the user's edit</summary>

![Original, unedited five-clip GPT-6 Luna draft in the native review interface](assets/video-agent/real-luna-review.jpg)

This is the **original 25-second draft**, not the exported final cut. Its first clip was explicitly described as lacking a clearly visible rabbit. The user directed its removal, leaving the other four five-second clips unchanged. The development agent carried out the instruction in the native UI; that is not an independent human blind review. Formal semantic scores remain unset and heldout tasks were not used for this development demonstration.

Footage: (c) copyright 2008, Blender Foundation / www.bigbuckbunny.org, [CC BY 3.0](https://creativecommons.org/licenses/by/3.0/); source trimmed and re-encoded.

</details>

<details>
<summary>See the manual review and verified-output interfaces</summary>

These are genuine local manual runs, with **zero model calls**. They demonstrate the interface and media path, not semantic selection quality.

![Manual clip review, with explicit human-selection labels](assets/video-agent/human-review-manual-validation.jpg)

![Verified output from the manual workflow](assets/video-agent/verified-manual-output.jpg)

Footage: (c) copyright 2008, Blender Foundation / www.bigbuckbunny.org, [CC BY 3.0](https://creativecommons.org/licenses/by/3.0/); trimmed, reordered and re-encoded.

</details>

## Video Toolkit

The existing desktop app and CLI remain available: clip recordings, replace audio, split video, create GIFs, run batches and reuse saved profiles. **Video Agent extends this repository; it does not rename it or replace the existing commands.**

[v2.1.0 downloads](https://github.com/Alaneel/video-toolkit/releases/tag/v2.1.0) · [Full installation & usage guide](#full-installation-and-usage-guide) · [Changes](CHANGELOG.md)

```sh
# Open the original desktop app
./target/release/video-toolkit

# Or use a deterministic command directly
./target/release/video-toolkit clipper recording.mp4 \
  --ranges 00:01:00-00:02:00 --output-dir clips
```

<details>
<summary>See the Toolkit interface and processing crates</summary>

![Video Toolkit desktop interface](assets/video-toolkit-ui.png)

<sub>Footage: Big Buck Bunny, (c) copyright 2008, Blender Foundation / www.bigbuckbunny.org, [CC BY 3.0](https://creativecommons.org/licenses/by/3.0/). [Media notes](assets/readme/ATTRIBUTION.md).</sub>

| Workflow | Implementation |
| --- | --- |
| Extract timestamp ranges | [Clipper](crates/clipper) |
| Make palette-optimized GIFs with a size target | [GIF converter](crates/gif_converter) |
| Split video or replace its audio | [Splitter](crates/splitter) / [Merger](crates/merger) |
| Discover inputs and process batches | [Batch processing](crates/batch_processing) |
| Save and reuse settings | [Profile system](crates/profile_system) |

FFmpeg and ffprobe are separate runtime dependencies. GIF transparency can modify inputs in place; review its backup option. Dynamically loaded plugins execute native code.

</details>

## Questions

<details>
<summary><b>Does anything leave my machine?</b></summary>

Conversion, editing, previews and file tools run locally with the engines above; there is no account and no telemetry. Downloads fetch only the link you enter. The Video Agent sends consented JPEG samples and bounded task metadata to OpenAI only after you configure a key and agree for that task; source video, audio and local paths stay on the device.

</details>

<details>
<summary><b>Are my originals changed, and how is an output checked?</b></summary>

Originals are read, never modified. New files get a `.converted` suffix in the output folder and never replace an existing file. Media outputs are fully decoded, PDFs are reopened and counted, and document containers are re-read before a job is marked ready; failed or cancelled jobs leave no partial files.

</details>

<details>
<summary><b>What happens when FFmpeg or ImageMagick is missing?</b></summary>

The sidebar's engine card turns amber and Settings lists each engine with its install command and a Copy button. Thumbnails fall back to type icons, and conversions that need a missing engine report it instead of starting.

</details>

<details>
<summary><b>Why Rust and egui?</b></summary>

A single native binary keeps the desktop, CLI and MCP server on the same typed request and validation code, so a safety rule (no overwrites, restricted demuxers, sandboxed ImageMagick coders) is written once. egui's immediate mode keeps UI state in plain Rust structs that unit tests can drive, including the command palette's keyboard handling.

</details>

## Develop

Use current master or preview **r2** for Unix crash tests. Earlier Agent previews were withdrawn because their test-only process-group signal could be misparsed on some Linux systems. [Testing safety correction](docs/test-process-safety.md).

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --locked --workspace --all-targets
# Real media integration tests; FFmpeg/ffprobe required
cargo test --locked --workspace --tests -- --ignored --test-threads=1
python3 -m unittest discover -s evals/video-agent -p 'test_*.py' -v
```

[Contributing](CONTRIBUTING.md) · [CI](.github/workflows/ci.yml) · [Packaging](.github/workflows/packages.yml) · [Agent architecture](docs/video-agent.md#architecture-and-reuse)

Repository code is [MIT](LICENSE). Dependencies and sample footage retain their own licenses; FFmpeg is not bundled. See the [open notice questions](docs/video-agent.md#dependency-notices) before redistributing the Agent candidate.

## Full installation and usage guide

<details>
<summary>Open platform setup, checksums, CLI options, profiles and plugin notes</summary>

<!-- The existing detailed guide is retained below during the documentation refresh. -->

## Quick start

### Download a prebuilt binary

Prebuilt packages do **not** require Rust. Get the package for your operating system and CPU from [Releases](https://github.com/Alaneel/video-toolkit/releases), together with that release's `SHA256SUMS` file.

Tagged releases use the archive/checksum layout below. Older releases such as v2.0.0 contain bare binaries instead. Current source checks still compile the project, but the [packaging workflow](https://github.com/Alaneel/video-toolkit/actions/workflows/packages.yml) skips binary uploads while the public-distribution license gate is unresolved. Build this Agent candidate from source for local review; do not expect downloadable preview artifacts. Once approved, package artifacts and `release-checksums` contain the archive and `SHA256SUMS` inside GitHub's outer ZIP files.

| Your machine | Archive name for 2.1.0 |
| --- | --- |
| Linux, Ubuntu 22.04+ / compatible x86_64 desktop | `video-toolkit-2.1.0-x86_64-unknown-linux-gnu.tar.gz` |
| macOS, Apple Silicon (M1 or newer, `arm64`) | `video-toolkit-2.1.0-aarch64-apple-darwin.tar.gz` |
| macOS, Intel (`x86_64`) | `video-toolkit-2.1.0-x86_64-apple-darwin.tar.gz` |
| Windows, x64 | `video-toolkit-2.1.0-x86_64-pc-windows-msvc.zip` |

On macOS, check **About This Mac** to choose the native package; `uname -m` also reports the current terminal's architecture. Archives contain the executable, license, README, installation notes, and a build manifest. FFmpeg is not bundled.

#### Install the runtime dependencies

Media conversion needs both [FFmpeg and ffprobe](https://ffmpeg.org/download.html) in your `PATH`. Profile management and native GIF transparency can run without them.

On Ubuntu 22.04, install the desktop runtime and FFmpeg:

```bash
sudo apt update
sudo apt install libgtk-3-0 libxcb-shape0 libxcb-xfixes0 ffmpeg
```

Ubuntu 24.04 and newer use [`libgtk-3-0t64`](https://packages.ubuntu.com/noble/libgtk-3-0t64) in place of `libgtk-3-0`; use the package provided by your distribution. A graphical desktop is needed to open the GUI, but the CLI can run without a display.

On macOS with [Homebrew](https://formulae.brew.sh/formula/ffmpeg), install FFmpeg with `brew install ffmpeg`. On Windows, use a build linked from the [FFmpeg download page](https://ffmpeg.org/download.html#build-windows), then add its `bin` folder, containing both `ffmpeg.exe` and `ffprobe.exe`, to `PATH`. Open a new terminal after changing `PATH`.

Check both programs before processing media:

```bash
ffmpeg -version
ffprobe -version
```

#### Verify and launch

In the folder where you downloaded the archive and `SHA256SUMS`, calculate the archive's SHA-256 hash and compare it with the matching filename in `SHA256SUMS`. Proceed only if the entire hash matches. Checksums detect damaged or mismatched downloads; these packages are not signed installers.

```bash
# Linux
sha256sum video-toolkit-2.1.0-x86_64-unknown-linux-gnu.tar.gz

# macOS (Apple Silicon example; use x86_64-apple-darwin for Intel)
shasum -a 256 video-toolkit-2.1.0-aarch64-apple-darwin.tar.gz
```

```powershell
# Windows PowerShell
Get-FileHash .\video-toolkit-2.1.0-x86_64-pc-windows-msvc.zip -Algorithm SHA256
```

Extract the package, enter its folder, and run the executable. On Linux:

```bash
tar -xzf video-toolkit-2.1.0-x86_64-unknown-linux-gnu.tar.gz
cd video-toolkit-2.1.0-x86_64-unknown-linux-gnu
./video-toolkit --version
./video-toolkit --help
./video-toolkit
```

On macOS (Apple Silicon example):

```bash
tar -xzf video-toolkit-2.1.0-aarch64-apple-darwin.tar.gz
cd video-toolkit-2.1.0-aarch64-apple-darwin
./video-toolkit --version
./video-toolkit
```

macOS packages are unsigned command-line executables, not notarized `.app` bundles. Launch them from Terminal. macOS may ask you to approve a downloaded executable; review the package's source and checksum before using Apple's [**Privacy & Security** approval controls](https://support.apple.com/en-us/102445). Do not disable Gatekeeper globally. If your security policy forbids unsigned downloads, build from source instead.

On Windows PowerShell:

```powershell
Expand-Archive .\video-toolkit-2.1.0-x86_64-pc-windows-msvc.zip -DestinationPath .
Set-Location .\video-toolkit-2.1.0-x86_64-pc-windows-msvc
.\video-toolkit.exe --version
.\video-toolkit.exe --help
.\video-toolkit.exe
```

Running without a subcommand opens the native desktop app. To use the CLI examples below from the extracted folder, replace `video-toolkit` with `./video-toolkit` on Linux/macOS or `.\video-toolkit.exe` in PowerShell. Alternatively, add the executable's folder to `PATH`.

### Build from source

Install the latest stable [Rust toolchain](https://www.rust-lang.org/tools/install) and the runtime dependencies above. Source builds also need your platform's native compiler/linker. On Ubuntu, install the development libraries used by the desktop UI:

```bash
sudo apt update
sudo apt install build-essential pkg-config libgtk-3-dev libxcb-shape0-dev libxcb-xfixes0-dev ffmpeg
```

```bash
git clone https://github.com/Alaneel/video-toolkit.git
cd video-toolkit
cargo run --release --locked
```

To build a standalone binary:

```bash
cargo build --release --locked
./target/release/video-toolkit --help
```

On Windows, the built executable is `target\release\video-toolkit.exe`. Prebuilt releases are the simpler choice if you do not already have a Rust development environment.

## CLI examples

```bash
# Extract two clips
video-toolkit clipper video.mp4 \
  --ranges 00:01:00-00:02:00 00:05:30-00:06:15 \
  --output-dir clips

# Export clips as WebM with compatible VP9/Opus encoding
video-toolkit clipper video.mp4 --ranges 00:00-00:15 \
  --output-dir web-clips --format webm

# Convert a WebM to a palette-optimized GIF targeting 5 MB (may fail if unattainable)
video-toolkit gif-converter demo.webm \
  --output demo.gif --width 480 --fps 10 --max-size 5 --optimize

# Merge a video with a replacement audio track
video-toolkit merger video.mp4 soundtrack.mp3 \
  --output final.mp4 --shortest

# Process a folder recursively
video-toolkit batch clipper ./recordings --recursive \
  --ranges 00:00-00:15 --output-dir highlights

# Explore the complete command surface
video-toolkit --help
video-toolkit formats
```

Every command is also available through Cargo during development by replacing `video-toolkit` with `cargo run --release --`.

Choose an output container with `--format` for clip, split, and their batch commands: `mp4` (default), `mkv`, `avi`, `mov`, `webm`, `flv`, `wmv`, `ts`, `m4v`, `mpeg` (or `mpg`), `vob`, and `ogv`. The desktop clip, split, and batch tools offer the same selection. FFmpeg must include the corresponding encoders. Defaults select compatible video/audio codecs; AVI, WMV, MPEG, and VOB use stereo audio, and MPEG/VOB use 25 fps. `--copy-codec` preserves the source codecs, which must already be supported by the chosen container. Custom split encoding options replace the default codecs.

The merger infers its container from `--output final.webm`, or accepts `--format webm` with a matching extension. Without an extension, it adds the requested extension (MP4 by default). Conflicting extensions and unknown formats are rejected before processing. The output always uses the video from the first input and the audio from the selected audio source. Batch slices include the source filename, for example `recording_slice_1.mkv`, so different source filenames keep separate outputs. Repeated inputs are processed once; different inputs with conflicting output names are rejected before any output is created. Rename those sources or run them into separate output directories.

## Reusable profiles

Save a preset once, then apply it to different inputs:

```bash
video-toolkit profile create web-preview --profile-type clipper \
  --params 'ranges=0-00:15,00:30-00:45' 'format=webm' \
  'output_dir=previews' 'recursive=true' 'parallel=false'

video-toolkit batch with-profile ./recordings \
  --profile web-preview --profile-type clipper

# Override this run without changing the saved preset
video-toolkit batch with-profile ./recordings \
  --profile web-preview --profile-type clipper \
  --output-dir review-clips --recursive=false --parallel=true \
  --pattern '\.mp4$'

# Export and import portable JSON presets
video-toolkit profile export web-preview --profile-type clipper --output web-preview.json
video-toolkit profile import web-preview.json
```

In the desktop app, open **Profiles**, select or create a preset, and choose **Use in Batch**. The app loads its settings into Batch Processing; choose inputs, review or adjust the settings, and start the job. Loading a preset does not start processing or change the saved preset.

Profiles use the following parameters and defaults. Numbers must be positive (`max_size` must also be finite), booleans are `true`/`false`, and unknown keys or conflicting aliases are rejected before processing.

| Profile type | Required parameters | Optional parameters and defaults |
| --- | --- | --- |
| `clipper` | `ranges`: comma- or space-separated `START-END` ranges | `output_dir=output_clips`, `format=mp4`, `copy_codec=false`, `suffix` |
| `gif_converter` | None | `width` (up to 480 px by default), `fps=10`, `max_size=5.0` MB, `optimize=false`, `output_dir=output_gifs` |
| `gif_transparency` | None | `backup=false`; modifies the input GIFs in place |
| `splitter` | None | `output_dir=output_slices`, `prefix=slice`, `format=mp4`, `custom_encode`, `force=false` |
| `merger` | `audio`: audio file or source-video path | `output_dir=output_merged`, `format=mp4`, `shortest=false`, `copy_codec=false` |

Every profile also accepts `recursive=false`, `parallel=true`, and `pattern` (an optional filename regex). Regex whitespace is preserved; an empty value disables filtering. Relative audio and output paths are resolved from the working directory when the job runs. With GIF optimization enabled, conversion starts at the requested width/FPS and may reduce them to meet the size limit. GIF transparency with `backup=true` preserves the original in a `.gif.bak` file and keeps that first backup on repeated runs.

The aliases `time_ranges`, `max_size_mb`, `create_backup`, `audio_file`, `use_shortest`, `output_format`, and `encode_options` correspond to `ranges`, `max_size`, `backup`, `audio`, `shortest`, `format`, and `custom_encode`. Supply one key from each pair. Empty optional `width`, `suffix`, `custom_encode`, and `pattern` values are allowed; required fields cannot be blank. Custom profile types can be stored and exported, but cannot be run by the built-in batch tools.

Profiles normally use the platform's application configuration directory. Use the global `--profiles-dir ./presets` option to select a portable storage directory for CLI commands or the desktop app. Profile names and custom type names must be portable filename components; imported metadata must match its stored name and type. Profile management and native GIF transparency remain available without FFmpeg. A missing input, invalid preset, empty match set, or failed media job returns a nonzero CLI exit status.

## Architecture

Video Toolkit is a Rust workspace with small, focused crates:

```text
video-toolkit
├── src/                    GUI/CLI entry point
├── crates/
│   ├── common             FFmpeg process, formats, validation, errors
│   ├── file_conversion    media and image conversion, previews, restricted inputs
│   ├── file_workflows     PDF, subtitle, document and download workflows
│   ├── video_agent        typed observations, plans, approval, durable execution
│   ├── clipper            timestamp-based extraction
│   ├── gif_converter      palette generation and size optimization
│   ├── gif_transparency   batch GIF processing
│   ├── splitter           vertical video slicing
│   ├── merger             audio extraction and media merging
│   ├── batch_processing   discovery, filtering, and parallel execution
│   ├── profile_system     persistent reusable settings
│   ├── plugin_system      dynamic plugin API and loader
│   └── ui                 egui desktop interface
└── plugins/
    └── watermark_plugin   reference plugin implementation
```

The processing crates depend on the shared `common` layer and remain independent of the GUI, so the same behavior is available from desktop and command-line workflows.

## Plugins

Plugins are dynamic libraries implementing the `Plugin` trait from `plugin_system`. Start with [`plugins/watermark_plugin`](plugins/watermark_plugin) as a working reference, build it in release mode, and place the resulting library in the platform plugin directory shown by the app.

Because loading a dynamic library executes native code, only install plugins you trust.

## Development

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --all-targets
# Requires FFmpeg/ffprobe: encode real fixtures, exercise the CLI, and probe outputs
cargo test --tests -- --ignored
```

CI checks formatting and Clippy on Linux and runs workspace tests on Linux, macOS, and Windows. Linux also executes real FFmpeg integration tests that verify containers, codecs, replacement audio, batch outputs, and saved-profile processing. Dependency-free CLI tests verify profile storage and native GIF workflows with FFmpeg removed from `PATH`. See [CONTRIBUTING.md](CONTRIBUTING.md) for the contribution workflow, and [CHANGELOG.md](CHANGELOG.md) for release history.

The release workflow builds explicit Linux x86_64, macOS Intel, macOS Apple Silicon, and Windows x64 targets. It packages executables on their build machines, verifies extracted archives before upload, and checks version tags against the Cargo package version. Preview runs do not publish releases. A matching version tag publishes archives and `SHA256SUMS` only after the third-party publication license gate passes; unresolved license gaps block public packages.

</details>
