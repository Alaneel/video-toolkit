# Video Agent: setup, workflow and boundaries

This experimental `2.2.0-rc.1` source preview adds a human-reviewed visual rough-cut workflow to the existing Rust workspace. Source publication and GitHub showcase updates are authorized; public Agent binaries remain blocked by the unresolved dependency notice review. No new Agent binary tag is released. The stable public v2.1.0 binary remains the legacy toolkit.

## Run the desktop application

The first tested target is macOS Apple Silicon. Install Rust 1.87–1.99 (Rust 1.100 cannot yet compile the macOS `objc2` 0.3 beta used by eframe 0.24; CI pins 1.99.0) and FFmpeg/ffprobe; install ffplay for source-interval and result playback. On macOS, `brew install ffmpeg` supplies these media tools. FFmpeg is a separate dependency, not bundled or relicensed by this repository. Build from this candidate checkout:

```sh
cargo build --locked --release
./target/release/video-toolkit agent
./target/release/video-toolkit agent --workspace /absolute/path/to/task-directory
# Dedicated app entry point (same native interface):
./target/release/video-agent
```

The desktop's **Observation and execution budgets** panel sets limits for a new task, including **Simultaneous frame extractions** (1–4, default 1). A diagnostic CLI task can use the same limit with `agent-task create ... --frame-workers 4` (`--max-concurrency` is an alias). Limits are persisted at creation; changing controls for a new task does not mutate a previously opened task.

The local Mac RC also has a double-clickable `Video Agent RC.app`. Its executable is the dedicated `video-agent` entry point; the legacy `video-toolkit` binary is included separately. On macOS this app appends existing `/opt/homebrew/bin` and `/usr/local/bin` to its own PATH so an ordinary Homebrew FFmpeg installation can be found without inheriting a shell. It does not modify system settings or install tools.

If the machine's selected Xcode requires an unaccepted license, select an already installed, licensed toolchain yourself. In this environment the existing Command Line Tools worked with `DEVELOPER_DIR=/Library/Developer/CommandLineTools`; no license was accepted automatically.

Without a subcommand the application still opens the original Video Toolkit interface. Existing CLI commands retain their behavior. The new `agent-task --help` commands are diagnostic/reproducibility helpers, not a substitute for the native interface.

For automation, `agent-task --json` provides a versioned response envelope, offline discovery, plan validation, whole-plan preview, fresh objective checks and bounded evaluation of explicit candidate plans. The separate `smart-iterate` command and native **AI preview feedback** panel can send actual rendered-result/source JPEGs for model-proposed revisions after separate explicit consent. See [the feedback guide](video-agent-feedback.md). Neither mode automatically changes the saved plan or grants approval/export authority; `smart-adopt` is an explicit human choice, followed by fresh exact-revision approval.

## Configure the one real provider

OpenAI Responses is the only production vision backend. Credentials are read from `OPENAI_API_KEY`, then `VIDEO_AGENT_API_KEY`, or a private JSON file at `$HOME/.config/video-agent/config.json`. `VIDEO_AGENT_CONFIG` can name another private file outside any Git checkout. Do not paste a key into chat, a command recorded in shell history, task JSON, screenshots or repository files. Configure it locally and launch/relaunch the application from that environment. GUI applications launched from Finder may not inherit shell variables.

Example structure for the private file, **not a file to commit**:

```json
{
  "api_key": "YOUR_LOCAL_SECRET",
  "model": "gpt-6-luna"
}
```

`VIDEO_AGENT_MODEL` overrides the model name. GPT-6 Luna and the explicitly configured legacy GPT-4.1-mini snapshot/alias have separate built-in budget settings. Other models require `input_usd_per_million`, `output_usd_per_million` and `image_tokens_upper_bound` in the private JSON. Choose a text+image model supporting Responses function calling, check its current schema and pricing, and rerun the real evaluation; arbitrary model IDs are not automatically compatible. The endpoint is fixed to verified-TLS `https://api.openai.com/v1/responses`, with redirects disabled.

The default is now [GPT-6 Luna](https://developers.openai.com/api/docs/models/gpt-6-luna), switched with the user's approval after three retained development failures from the old model. Requests explicitly use Responses, `reasoning.effort=low` and standard `service_tier=default`; the existing 2,500-token output cap includes reasoning tokens. The legacy `gpt-4.1-mini-2025-04-14` remains configurable but is [scheduled for shutdown on January 14, 2027](https://developers.openai.com/api/docs/deprecations#2026-10-14-gpt-4-series-model-deprecations). A supported API contract is not semantic acceptance; see the actual evaluation status.

Current [standard short-context rates](https://developers.openai.com/api/docs/pricing) for Luna are $0.10 per million input tokens, $0.125 for cache writes and $0.50 for output. Local estimates use the higher $0.125 input rate and $0.50 output rate, without assuming cache hits, plus a configured 2,048-token allowance for each product thumbnail of at most 640×360 pixels. Larger Luna images require a higher explicit local image allowance and still obey the global 2,048-pixel dimension limit. The allowance is a local safety estimate, **not an official Luna image-token formula or guaranteed upper billing bound**; the image guide does not currently specify Luna's exact multiplier. Requests whose local input reservation exceeds 272,000 tokens are refused rather than silently applying short-context prices. The legacy model retains its separate $0.40/$1.60 rates and patch estimate. The local guard reserves input/image estimates plus the configured maximum output tokens before sending; completed responses reconcile reported usage, and reported overages are retained and rejected. Failed/interrupted requests retain reservations because billing may be unknown. These are not provider invoices or an account spending guarantee. Set provider-side project/account controls too. Price changes and model migration require configuration review.

Prompt `video-agent-vision-v4` explicitly supplies per-clip and total duration bounds, interval/evidence rules and explanation limits. It follows retained v1/v2/v3 development failures. Every supplied sample also has an optional arithmetic-only legal time-window example; these are not relevance labels and do not choose the plan. The model still selects, requests observations, proposes another valid range or refuses. A rejected proposal stops immediately; only another explicit user action sends a new request, with fixed rules and the prior proposal's numeric timing facts and known source/sample IDs. Raw errors, explanations and paths are not copied into this feedback. It does not expand budgets, approve a plan or erase failed attempts.

All locally observed frames stay in the task, but each new model request uses at most **16 images**. When there are more, a deterministic, semantic-free policy allocates slots across sources with observations and selects evenly spaced actual timestamps, including each source's endpoints. Smaller sets retain their original order. This bounds repeated context without lowering the image allowance or enlarging the task's token/cost budget. The per-call `sample_ids` record identifies the actual subset; saved but unsent frames cannot support that call's proposal. This is not a memory of an unseen image or complete-video understanding.

## Local speech transcription (optional)

The Agent can hear what is said, not only see sampled frames. Transcription runs **on this computer** with [whisper.cpp](https://github.com/ggml-org/whisper.cpp)'s `whisper-cli`; audio is never uploaded. Install it separately, like FFmpeg (`brew install whisper-cpp` on macOS), or set `VIDEO_AGENT_WHISPER_CLI` to an absolute path. It is an external, separately licensed (MIT) tool and is not bundled.

**Model files are never bundled.** The desktop **Speech transcript · local** card and `agent-task models` list the supported ggml models with their exact byte sizes. A model is downloaded only after you tick a consent box that names that model's file, decimal size and byte count, or pass the exact byte count on the command line:

```sh
./target/release/video-toolkit agent-task models
./target/release/video-toolkit agent-task download-model --model base.en --accept-download-bytes 147964211
./target/release/video-toolkit agent-task transcribe /path/to/task --model base.en
./target/release/video-toolkit agent-task transcript /path/to/task
```

| Model | Languages | Size |
| --- | --- | --- |
| `tiny.en` / `tiny` | English / multilingual | 77.7 MB |
| `base.en` (default) / `base` | English / multilingual | 148.0 MB |
| `small.en` / `small` | English / multilingual | 487.6 MB |

Downloads come only from `huggingface.co/ggerganov/whisper.cpp` at the pinned commit `5359861c739e955e79d9a303bcbc70fb988958b1`, over verified TLS, with redirects limited to Hugging Face hosts. The size and SHA-256 are checked while streaming, before a no-clobber publication into the application data directory (`~/Library/Application Support/Video Toolkit/models/whisper` on macOS, `%LOCALAPPDATA%\Video Toolkit\models\whisper` on Windows, `$XDG_DATA_HOME/video-toolkit/models/whisper` elsewhere; `VIDEO_AGENT_MODEL_DIR` overrides it). A small provenance file records the URL, revision, digest and consent. A file of the wrong size is never used or replaced. Every transcription re-verifies the model and `whisper-cli` binary digests first.

The stage extracts each audio-bearing source's first audio stream to 16 kHz mono PCM with FFmpeg, then runs a fixed `whisper-cli -nfa --dtw <model> -ojf` command with no shell and no model-chosen arguments. Word times come from whisper.cpp's DTW token alignment (`t_dtw`), using the alignment heads preset for the chosen model; DTW needs flash attention off. Adjacent sub-word tokens are merged into words, and scripts written without spaces keep one unit per token. A word starts at its first token's DTW time and ends where the next word starts, or 1.5 s later, whichever is first; a segment spans its words. The transcript records this as `word_timing: "dtw:<model>"`. A `whisper-cli` build that reports no DTW times is refused rather than timed another way. Times are clamped to the source and normalized to be monotonic.

Whisper's plain decoder timestamps are not used. In a development run they stretched an eight-word sentence spoken in 2.4 s across 10.5 s of following film audio, so a text cut that kept five words still exported all eight. DTW times placed the same words within about 0.1 s of the narration, and the re-run cut matched its words. DTW is still not a forced alignment: one of eight narrated lines in that run started about 1 s early. Treat a cut as a starting point and listen to it. English-only models always use `en`; multilingual models take `auto` or a two- or three-letter language code.

Transcripts are content-addressed task files, `transcripts/<source-id>-<sha256>.json`, published without overwriting. Each record in `task.json` binds a file to its digest, source hash, engine and model. Every read checks the digest, the source and engine binding and the transcript's structure. The stage uses the same execution clock, process timeouts and cancellation as sampling. Cancel kills the running child; finished sources stay recorded and are skipped on resume. A transcript published just before an interruption is verified and adopted instead of being recognized again. A missing or altered file is dropped from the journal and transcribed again; an altered file at its own content address is moved aside, not overwritten. A task keeps one engine and model; to use another, create a new task. Sources without audio are recorded as such. The limit is four hours per source, within the task's process timeout (default 120 seconds, adjustable per task).

**Cloud boundary.** Transcript text and word timestamps go to the vision model only under the same explicit cloud consent that covers frames, and only if that consent was granted under the current wording, which names transcript text. A task consented before this wording existed is treated as frame-only until you grant consent again. Revoking consent stops transcript text too.

### Transcript-aware planning

With that consent, `agent-task analyze` and the desktop **Analyze** step send each transcript alongside the frames (prompt `video-agent-vision-v6`). Every word is labelled with its index, and with its own start and end times when the request carries at most 800 words. Up to 2,000 words it carries word indices with segment times only. A source whose transcript would push a request past 2,000 words is not sent; the task history records that, and clips from that source need no citation. Source paths, source hashes and engine digests are never part of the request.

Version 6 also lists `optional_speech_windows`: one arithmetic window per transcript segment, from its first word's start to its last word's end, when that fits the clip limits and contains a sample. Like the per-sample windows, these are not relevance labels. They exist because v5 proposals in a development run copied a sample-centred five-second window that cut through the middle of the cited sentence, and both were refused by the inside-the-clip check.

Every proposed clip answers a `transcript_citation` field: the inclusive first and last word it is about, or null. Local checks, not the model, decide whether a proposal is accepted:

- a citation must name words that exist in the transcript that was sent for that clip's source;
- every cited word must lie wholly inside the clip;
- a clip that contains a complete transcribed word must cite at least one;
- a citation for a source whose transcript was not sent is refused.

A refused proposal is recorded and not applied, like any other invalid proposal. The next explicit attempt tells the model only typed facts about it: the cited indices, whether they were in range and inside the clip, and how many complete words the clip contains. The model's prose is never echoed back.

An accepted citation is stored in the plan with the transcript's SHA-256, so the approved digest covers it, and plans without citations keep their earlier JSON and digests. Review shows the quoted words beside each clip with their times. A human trim may leave cited words outside a clip; review then says so, and the citation stays as provenance. People cannot rewrite a model's citation or attach one to a manual clip. If the transcript changes or is no longer valid, the plan no longer validates. `agent-task transcript` also prints `plan_citations` with each clip's quote. Transcripts are machine speech recognition, so a quote can be wrong even when its citation is valid.

### Cut by text

On the review page, **Cut by text** on a clip opens its source transcript around the clip. It shows each sentence in the clip plus one on each side; a sentence ends at terminal punctuation or where whisper.cpp started a new segment. Words inside the clip are shown normally and words outside it are dimmed. Click a word and shift-click another to select a span. Then:

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../assets/readme/agent-cut-by-text-dark.png">
  <img src="../assets/readme/agent-cut-by-text-light.png" alt="A review clip with its Cut by text panel open: three transcript sentences with timecodes, words 18 to 24 selected, the cited quote above with a warning that some cited words now fall outside the clip, and buttons to set in and out points to the selection, delete it, or delete a sentence" width="100%">
</picture>

- **Set in/out to selection** moves the clip's in point to the start of the frame showing the first selected word, and its out point to the end of the frame showing the last one. A selection shorter than 0.1 s is extended to the next frame boundary past 0.1 s. One longer than the per-clip cap is refused.
- **Delete selection** or **Delete sentence** removes those words from the clip. Words at the head or tail trim it. Words in the middle split it: the original clip keeps the part before them, with its reason, evidence and citation, and a new clip labelled `MANUAL` holds the part after. A piece shorter than 0.1 s is dropped, and an edit that would leave nothing is refused.

Every cut lands on the source's frame grid. The grid comes from ffprobe's nominal frame rate (`r_frame_rate`) for the first video stream, starting at that stream's first frame. Times count from the start of the file, which is where export seeks from, so a video stream that starts after its audio shifts the whole grid. A boundary is the integer millisecond just at or below a frame's start: a clip that starts there includes that frame and excludes the one before it. At 29.97 fps, for example, the boundaries are 0, 33, 66 and 100 ms. On variable-frame-rate video the average rate differs from the nominal one, so the panel says that cuts follow the nominal grid and may be a frame off.

Text edits change the draft, exactly like dragging in/out points. Saving it with **Save edits · revoke old confirmation** goes through the same revision check: it advances the plan revision, revokes any approval and records a `human_edit` event. The clip is then marked as a human edit. A model citation is kept as provenance; review warns when cited words now fall outside the clip. The same edits are scriptable against the saved plan:

```bash
./target/release/video-toolkit agent-task cut-text /path/to/task --revision 3 --clip clip-1 --keep-words 12-18
./target/release/video-toolkit agent-task cut-text /path/to/task --revision 4 --clip clip-1 --delete-words 15-16
```

`--revision` must be the saved plan's current revision, so an edit based on a stale view is refused. Approve the new revision before exporting.

## Use the native workflow

1. **Sources & intent:** choose one local video initially, or up to three with the default limit. Choose an independent task-parent directory outside the repository. Enter the desired visual content, approximate duration and budgets. Create a task to probe streams and fingerprint the original without modifying it.
2. **Observed frames:** generate the local timestamped storyboard and, optionally, a local speech transcript. Review what was actually sampled. Grant explicit consent only for footage you may send to OpenAI; this includes bounded follow-up JPEG observations, intent, source IDs, timestamps, dimensions and the text of this task's local transcripts with their word timestamps. No original paths, source video or audio are included in the model request. Intent, images and transcript text can still contain sensitive information.
3. **Ask the vision model:** the real backend can request a bounded interval observation or propose evidence-linked clips. The interface records reasons and uncertainty, requested and returned model IDs, prompt version, sample identities, usage and failure states. It does not claim complete-video or audio understanding. A missing key disables this action; an HTTP/schema/budget error is shown, not replaced by fabricated candidates.
4. **Human review:** play each clip as it will export (framing, captions and audio), inspect additional local frames, change in/out points, reject clips, change order, or add explicitly human-selected intervals. Save edits, then confirm that exact saved plan. A dirty or subsequently changed plan is not exportable under an old confirmation.
5. **Result:** export the confirmed plan. Open/play the completed file and use re-check to verify it again. Success requires expected streams/duration and a full decode, not merely a zero exit code or a file on disk.

The expandable **Manual workflow — no AI** option lets you test human editing and local export without credentials. Its first bounded interval is explicitly labeled manual; it is neither semantic selection nor a model demonstration.

## Media policy

Export is H.264 MP4 at 30 fps. The plan's output spec (`crates/video_agent/src/render.rs`) chooses the canvas and how the source fills it.

- **Canvas:** Draft 640×360 (the default, and the only format before output specs), Landscape 1920×1080, Vertical 1080×1920 or Square 1080×1080.
- **Fit:**
  - the whole picture with bars;
  - fill and crop the centre;
  - the whole picture over a blurred fill.
- **Captions:** attach a SubRip or WebVTT file per source. Its timed lines are stored in the plan and burned in with libass and the bundled DM Sans Bold. Captions are sized to the canvas and sit higher on vertical video, clear of platform buttons. Scripts DM Sans lacks fall back to system fonts.

The output spec is part of the edit plan, so changing the framing or captions changes the plan digest and needs a new confirmation. A plan that keeps the default output serializes exactly as before, so existing approvals and cached shards stay valid. Every shard and the final file are checked for the canvas size, as well as duration, audio and a full decode.

Clip previews are renders, not seeks into the source. Playing a clip renders it through the same filter chain, encoder settings and audio policy as export, then plays that file. A real-FFmpeg test checks that the reviewed render is byte-identical to the exported clip. This also makes previews frame-accurate: a player seeking in a source starts at the previous keyframe, which can be seconds early. Unsaved draft settings can be previewed before they are saved.

The `PreserveWithSilence` policy uses the first audio stream, re-encodes to stereo AAC at 48 kHz, and supplies silence when a clip has no audio. It is not source-quality passthrough. `Mute` exports no audio stream. Clips are hard cuts without transitions, voiceover or a full timeline editor. Preview plays the rendered clip in a separately managed ffplay process; if ffplay is unavailable, install it before claiming playback validation.

Inputs must be ordinary local media files, not network URLs or playlists. The model never supplies a filesystem path, executable or codec argument. Fixed FFmpeg/ffprobe calls disable overwrite and use bounded timeouts. Output is stored separately under the task; no original is changed or silently replaced.

## State, cancellation and recovery

Each task stores `task.json`, `execution-ledger.json`, `frames/`, `transcripts/`, `shards/` and `exports/`. Optional feedback adds `previews/`, `preview-trajectory.json`, `feedback-runs/`, `feedback-frames/` and a small head pointer. State includes source SHA256/size/mtime, samples and hashes, transcript digests and engine identity, consent, model decisions and usage, plan revisions, human provenance, approval digest and export verification. Keep this directory private: it contains source paths, intent, images and records even though it contains no API key.

Task writes are atomic and process-locked. Frame/shard publication is journaled before a no-clobber filesystem operation. Reopening validates inputs and reuses completed stages/shards; a changed or missing source makes the task stale and revokes approval and cloud consent. A changed plan needs a fresh confirmation. An already verified export for that plan is rechecked and reused, not duplicated.

Cancel stops local child processes and retains completed work. Cancellation during a blocking cloud request may wait until its bounded HTTP timeout; it does not guarantee the provider stopped billing. Unknown usage stays charged against the local budget. If local admission stops before the provider is entered, the record is `not_sent`: token/cost reservations are refunded, but the local attempt still counts toward the call limit. No automatic network retry is sent. Retry is an explicit human action within the remaining call/frame/token/cost/time budget. Incomplete temporary files are never presented as finished results. Recovery is at stages or verified clip shards, not at an arbitrary frame inside an interrupted encode.

Default limits: 12 initial / 36 total frames, 4 model attempts, 2,500 output tokens per call, 100,000 total token accounting, $0.25 estimated cost, 600 seconds accounted execution time, 120 seconds per local media command, 45 seconds per model request, three sources, one frame-extraction worker, 15 seconds per clip, 120 seconds total output. Limits are validated and shown in the interface. Increasing a supported bound is an explicit local choice, not a model action. Time spent waiting for human review is not execution time.

`max_concurrency` now controls 1–4 simultaneous local JPEG extraction workers for both the initial storyboard and bounded follow-up observation. It is not a number of cloud requests, independent Agent tasks or FFmpeg CPU threads. Model requests, source checking, human confirmation and ordered export remain sequential. A coordinator alone holds the task lock and publishes records; workers only extract into independent task-owned temporary directories. The coordinator admits unknown seeks against their worst-case remaining frame allowance before starting any worker, joins/drains every worker before proceeding, verifies sources, then records and publishes results in deterministic request order with actual-PTS deduplication. A failed/cancelled batch publishes no incomplete new observations; earlier completed batches remain reusable.

The frame-credit counter covers journaled unique observation records and charged human-only preview attempts, not every failed decode attempt. Observation metadata is journaled before image publication; after interruption a missing image must be regenerated and verified before use. A human preview is charged before extraction, and a failed/cancelled preview can retain that credit without a saved JPEG. The storyboard list and each request's recorded sample IDs, not this counter, identify model-visible evidence. Discarded temporary work is still subject to execution deadlines and durable wall-time accounting. `peak_media_workers` is a recorded extraction-worker peak, while `media_worker_ms` sums returned workers' wall durations and may exceed elapsed execution wall time under parallelism; it does not consume the execution budget a second time. History records actual FFmpeg child PID/start/end spans against a shared monotonic batch clock for auditing overlap. Work lost before a hard kill is not reconstructed as measured worker telemetry.

Before each bounded hash/media/model step, an atomic, synced execution ledger reserves at least 5 ms and at most the smaller step deadline or remaining budget. Normally completed steps settle measured time (rounded up to milliseconds) and refund unused time. If the owning process dies, the next exclusive owner charges that abandoned upper bound exactly once; unknown interrupted time is never silently reset to zero. `elapsed_ms` includes measured execution and recovered conservative charges, `conservative_elapsed_ms` identifies the latter, and `execution_reserved_ms` shows the current in-flight upper bound. Fresh source/output checks on reopening are also budgeted. Exhausted tasks remain viewable as saved metadata, without fresh fingerprint verification or export/playback authorization; further processing is refused.

This is crash-conservative **accounting and admission control**, not an OS-enforced CPU/runtime quota. File-system stalls, process scheduling and bounded watchdog polling can add overhead. If only the owning app is killed, an already spawned FFmpeg process may outlive its watchdog; the application cannot promise a wall-clock stop for that orphan. Real tests separately kill a worker/media process group to verify one-time budget reconciliation, and kill only a production export owner after a verified shard checkpoint, clean up any orphan media in the test harness, then resume in another process and verify shard reuse and final output. These are not power-loss tests or real-model semantic evaluations.

Existing pre-ledger tasks migrate from their saved execution counter and explicitly record that older uncheckpointed work cannot be reconstructed. Once journaling is enabled, a missing, foreign, symlinked or malformed ledger fails closed instead of silently migrating again. These local files are not tamper-proof or signed. Initial source inspection now reserves before hashing/probing; interruption before inspection finishes leaves an incomplete directory without a valid `task.json`, which cannot be opened as a completed inspection.

## Architecture and reuse

`crates/video_agent` contains typed domain data, private provider configuration, bounded media operations, atomic task storage and orchestration. `crates/ui/src/agent_app.rs` is the native interface. The existing `common::VideoFormat::MP4` codec/muxer policy is reused. The old clipping APIs do not offer cancellation, write-ahead recovery or no-clobber publication and use overwrite flags; the small new execution adapter supplies those missing guarantees without replacing FFmpeg or changing legacy workflows. Initial planning exposes only `observe_interval` and `propose_plan`; preview review exposes only the separately typed `review_cut`. Neither tool surface can approve, export, install tools or execute commands. Adoption, approval and export remain deterministic human-facing actions.

## Validation and known gaps

Run the workflow tests and separate real media suite:

```sh
cargo test --locked --workspace
cargo test --locked -p video_agent -- --ignored --test-threads=1 --nocapture
python3 -m unittest discover -s evals/video-agent -p 'test_*.py' -v
```

The ignored `real_whisper_transcribes_synthesized_speech_with_word_timestamps` test needs `whisper-cli`, an already downloaded model (`VIDEO_AGENT_TEST_SPEECH_MODEL`, default `base.en`) and macOS `say`. It never downloads a model. It also cancels a run while `whisper-cli` is working and checks that the process is gone and nothing was recorded. CI skips it because its runners have no whisper.cpp. It also checks that the transcript records DTW word timing and that the last word starts inside the synthesized speech rather than in the silence after it. It has passed locally on macOS Apple Silicon with Homebrew whisper.cpp 1.9.6 and `base.en`; it checks transcription only. A single end-to-end development run with planning, a text cut and export is recorded in [the transcript evidence](../evals/video-agent/results/dev-rabbit-narrated-transcript-20261204.json). Ordinary tests cover transcript storage, resume, cancellation, tamper handling and the whisper JSON parser with a labelled simulated engine, plus the transcript request payload, consent gating, every citation rejection, retry facts, citation provenance under human edits and quotes, with labelled simulated vision and speech. Frame-grid snapping, sentence splitting and text trims and splits have unit tests, and so do the review panel's actions, run headlessly. The ignored `frame_grid_boundaries_match_where_export_seeks_even_when_video_starts_late` test checks, on a 29.97 fps clip and on a copy whose video starts 50 ms late, that seeking to each boundary starts on that frame and seeking 1 ms later starts on the next. The ignored `cut_by_text_snaps_to_the_source_frame_grid_and_needs_fresh_approval` test cuts a real 29.97 fps clip by text with a simulated transcript. It checks that approval is revoked and a stale revision is refused, then approves again and verifies the export.

Scripted providers are labeled simulations. The public-material harness, frozen tasks, interval baseline and human rubric are in [the evaluation guide](../evals/video-agent/README.md). Legal source and attribution are documented there and in [the materials notes](video-agent-materials.md).

Genuine calls on consented public development footage began on 2026-10-18. Three legacy-model proposals failed deterministic validation and remain in the results. User-approved GPT-6 Luna then made two bounded observation requests, retained an initial citation rejection and produced a validated five-clip, 25-second draft. The draft still included a burrow-only shot without the requested visible rabbit; structural acceptance did not make that selection relevant. The user explicitly instructed the development agent to remove that first clip and export the remaining four. The native UI saved and approved revision 2 and produced the [actual 20-second demonstration](https://raw.githubusercontent.com/Alaneel/video-toolkit/master/assets/video-agent/luna-human-edited-20s.mp4), independently probed, fully decoded and played in VLC. Formal human semantic comparison remains pending; this user-directed workflow check is not a blind score for the original draft. See [the current status and all retained failures](../evals/video-agent/results/status.json). No claim of better relevance, recall or faithful reasoning is justified by these checks. Windows, Linux and Intel Mac are not runtime-validated for the new Agent; source portability and legacy release matrices do not establish Agent support. The current Mac binary candidate is unsigned/unnotarized, has external FFmpeg/ffplay dependencies and is not a public binary release.

## Actual local evidence

[The evidence record](video-agent-evidence.json) separates the real-model/user-directed export from earlier zero-model manual walkthroughs and pending semantic evaluation. The real-model export has 20 seconds of source intervals, a 19.999674-second video stream (599 frames) and a 20.021333-second container including AAC padding. Source fingerprints remained unchanged; its [media attribution and exact modifications](../assets/video-agent/ATTRIBUTION.md) accompany the public MP4. Its original 25-second draft and rejected attempts remain available. The actual GUI runtime used the declared local `42f1909` core snapshot; the final public source additionally contains later testing and documentation fixes, not a retroactive claim that this older app ran the final release tree.

Five earlier manual screenshots are under `assets/video-agent/`: local storyboard, edited manual plan, cancelled export, verified result and actual QuickTime playback. That walkthrough produced an ordered 27-second MP4 from prepared source ranges 30–45s and 10–22s, with zero model calls and no cloud consent. Video duration is 27.000s; the container is 27.021333s because AAC has padding. The original SHA256 remained unchanged. The manual GUI run demonstrates cancel/resume from retained stages; reuse of an already encoded shard is separately covered by the live-encoder cancellation test. The new real-model export did not repeat interruption/resume or establish a continuous screen recording.

The local companion `manual-ui-snapshot-walkthrough.mp4` is a 25-second **still-screenshot walkthrough**, not a continuous screen recording or a real-model demonstration. `manual-workflow-output.mp4` is the actual exported video. Keep the included media attribution with either file: (c) copyright 2008, Blender Foundation / www.bigbuckbunny.org, [CC BY 3.0](https://creativecommons.org/licenses/by/3.0/); trimmed, reordered and re-encoded. The unmodified source is acquired through the licensed-material harness, not shipped as private task data.

A follow-up using the extracted `4c05e71` app completed the real two-source desktop path: an audio-bearing development source and a silent derivative, 12 timestamped samples, human preview, trim and cross-source reordering, revision-bound confirmation, export, reload and re-check. The 8-second MP4 plays in QuickTime; measured audio is silent in the first interval and non-silent in the second. Source hashes stayed unchanged. This is additional **manual, zero-model-call** evidence, not a semantic evaluation, and it does not retroactively test later execution-accounting changes. Details and file hashes are in the evidence record; the actual media and screenshots are retained in the separate local follow-up delivery.

## Dependency notices

[THIRD_PARTY_NOTICES.txt](../THIRD_PARTY_NOTICES.txt) mechanically inventories the locked Mac-target normal/build dependency graph, original license/notice texts, five embedded font notices (including the hash-bound DM Sans asset) and the Rust standard-library notices. Supplemental texts are tied to fixed upstream commits with URL/SHA256 provenance under `third_party/licenses/`; they are not copied from a moving branch. Dependency source caches, OS font files and external FFmpeg distributions are not bundled. The application's embedded fonts and the separately inventoried DM Sans source asset retain their original notices.

This is not a completed legal/compliance audit. Five old packages still lack a recoverable original code-license text in their published crate and the checked exact upstream tree: `block 0.1.6`, `dispatch 0.2.0`, `malloc_buf 0.0.6`, `objc-foundation 0.1.1`, `objc_id 0.1.1`. Their declared SPDX/authors/repository metadata is preserved; missing original text is explicitly unresolved, not replaced with a fabricated license. The current binary is for local private review. Resolve the remaining notice questions before public binary distribution.

The earlier six-gap review remains historical evidence. For `system-configuration-sys 0.5.0`, the packaged VCS commit `592a485…` is still unavailable. A separate [fixed official version commit](https://github.com/mullvad/system-configuration-rs/commit/d464f4fee68328353d2bcee27e9422ff3cf7a1fd) contains the original MIT and Apache license files and all nine authored package files byte-for-byte, including its original version-0.5.0 Cargo manifest. The offline collector validates this explicit source-match chain against the locked archive and installed files; it does not substitute a moving branch, infer a match from the version tag, or relabel the unavailable packaged commit. [The provenance inventory](../third_party/licenses/manifest.json) preserves both the original failure and the separately verified match. The seven-line source header remains a copyright/reference notice, not the full license grant and not what closes this text gap. This mechanical collection does not approve public distribution.

Public packaging fails closed: source builds still run, but package/checksum uploads are skipped while distribution is unapproved, and tagged binary releases fail the gate. Clearance requires resolved notice inventories and an explicit review bound to the target, notice hash and Cargo.lock hash. The current inventory covers Mac ARM64 only; restoring the full legacy release matrix also requires reviewed inventories for each other target. A source-only preview is not a binary-distribution approval.

Recheck the collection from a full source checkout with the same installed Rust toolchain and cached dependencies: `python3 scripts/third_party_notices.py --check`. Acquisition of supplemental public license text is an explicit opt-in operation; normal generation/checking is offline. See the script's help for that separate workflow.
