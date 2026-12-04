# Changelog

All notable changes to Video Toolkit are documented here. The project follows [Semantic Versioning](https://semver.org/).

## [Unreleased]

### Desktop redesign

- Rebuild the desktop shell: an inset content panel on the window background, a right-hand inspector with a pinned action footer, and the engine status moved from a bottom bar into the sidebar.
- Convert is one workspace: a start page with recipes, then a file list that doubles as the queue (thumbnails, planned format, live progress, verified size change), with format tiles that disable targets no input can reach and a result card when the run ends.
- Merge "File tools" and "Editors" into a single Tools library. Clip, GIF, GIF transparency, split and merge now share one editor frame: a large source card with a preview (split shows its five slices), settings in the inspector, and a pinned action that says why it is disabled or how the last run went. Dropping a file on an editor sets its source.
- The PDF, subtitle, document and download studios use the same inspector layout, with the queue as an Activity list beside the options.
- Shortcuts: ⌘1–⌘6 for Convert, Tools, Video Agent, Batches, Profiles and Plugins; `/` opens the command palette.

### Video Agent output formats

- Export to a 640×360 draft (default, unchanged), 1920×1080, vertical 1080×1920 or square 1080×1080, with bars, a centre crop or a blurred fill.
- Burn in captions from a SubRip or WebVTT file per source. They use libass and the bundled DM Sans Bold, are sized to the canvas, and sit higher on vertical video.
- Framing and captions are part of the edit plan, so they are covered by approval. Plans with the default output keep their digests, approvals and cached shards. Shards and finished files are checked for the canvas size.
- Clip previews now render the clip through the export pipeline and play the result, including unsaved draft settings. The preview is byte-identical to the exported clip and frame-accurate; seeking in the source started at the previous keyframe.

### Video Agent: local speech transcript

- Add an optional local transcription stage using whisper.cpp's `whisper-cli`, invoked with fixed arguments, a bounded timeout and a reaped child on cancel. Audio is never uploaded. `whisper-rs` was evaluated and not adopted: its current release needs Rust 1.88 (above the tested 1.87 minimum), adds a C++/CMake/bindgen build to every CI platform and leaves one more dependency without a recoverable licence text.
- Download ggml speech models only after explicit per-model consent that names the exact byte size. Downloads come from a pinned Hugging Face revision, are size- and SHA-256-verified while streaming, are published without overwriting into the application data directory, and are re-verified before each use. No model is bundled.
- Store word-level transcripts (segment-level when the engine reports no token timestamps) as content-addressed task files journaled in `task.json`, bound to the source hash and engine identity. Transcription resumes, cancels and recovers interrupted publications like the other stages. Altered files are never read and are moved aside rather than overwritten.
- Desktop **Speech transcript · local** card and `agent-task models`, `download-model`, `transcribe` and `transcript` commands.
- Cloud consent wording now names transcript text. Consent granted under the older frame-only wording does not cover transcripts.
- Transcript-aware planning (prompt `video-agent-vision-v6`): under consent that names transcript text, the model receives each source's transcript as word-indexed text with times (at most 2,000 words per request). Every proposed clip cites an inclusive word span bound to the transcript's SHA-256. Local validation refuses out-of-range spans, cited words outside the clip, speech left uncited and citations of transcripts that were not sent. Retry feedback carries only typed citation facts. The request also lists `optional_speech_windows`, one per transcript segment, so a clip can hold a whole cited sentence; v5 proposals that clipped a sentence were refused in a development run.
- Word times come from whisper.cpp's DTW token alignment (`-nfa --dtw <model>`), recorded as `word_timing` in the transcript. A word ends where the next begins, or 1.5 s later. Builds without DTW output are refused. The plain decoder timestamps stretched a sentence over the following silence, so a text cut kept words that were not selected.
- Review shows each clip's cited quote and its times, and warns when a human trim leaves cited words outside the clip. Model citations cannot be edited or attached to manual clips. `agent-task transcript` prints `plan_citations`. Plans without citations keep their digests.
- Cut by text: the review page's **Cut by text** panel shows the clip's transcript sentence by sentence. Selecting words sets in/out points, and deleting a sentence or a selection trims the clip at a head or tail and splits it in the middle (the remainder becomes a `MANUAL` clip). Cuts snap to the source's frame grid from ffprobe's nominal frame rate. Edits change the draft and go through the existing revision-bound save, which revokes approval. `agent-task cut-text --revision N --clip ID --keep-words A-B | --delete-words A-B` does the same against the saved plan.

### Reliability hardening

- Patch dependency advisories: `pypdf` 6.21.4 and `soupsieve` 4.0.0 in the workflow runtime; `bytes` 1.12.2, `rand` 0.8.8, and `reqwest` 0.12 for the Video Agent client (`rustls` 0.23.46, `rustls-webpki` 0.103.17). `webpki-roots` is now CDLA-Permissive-2.0.
- `system-configuration`/`-sys` are no longer shipped after the `reqwest` upgrade. Notice collection treats a historical licence gap for a crate outside the shipped closure as retired; its recorded source match and history are preserved, still five unresolved items.
- Isolate MCP stdio behind bounded input/output queues and acknowledge complete output delivery; client backpressure also terminates idle-input sessions without indefinitely holding file-worker cancellation or EOF cleanup. Document the single-process blocked-I/O shutdown boundary.
- Bound conversion/workflow subprocess pipe draining and conversion progress queues, and clean up owned Unix process groups before reaping their leaders; retain explicit non-Unix process-tree limits.
- Preserve fixed local preview-review rejection reason codes without storing raw model arguments, unknown free-form diagnostics or private paths; do not reconstruct missing reasons in historical runs.
- Include the hash-bound embedded DM Sans font notice in collection and local RC packaging, while preserving the public binary gate.
- Recover the original `system-configuration-sys 0.5.0` license texts through a pinned official release-source match, without claiming its unavailable packaged VCS commit was recovered. Five original-text gaps and target-specific distribution approval remain unresolved.
- Preserve complete newer Rust copyright bundles with an 8 MiB limit specific to `THIRD_PARTY_NOTICES.txt`; keep review JSON and ordinary RC documents at 2 MiB, retain full credential scanning and distribution gates, and prepare locked dependency sources before offline provenance tests in CI.
- Distinguish the reference study's historical gap snapshot from the current local implementation in the machine feature inventory.
- Make desktop stroke widths explicit and keep UTF-16 subtitle-prefix scanning compatible with Rust 1.87 and newer compiler checks; cover both byte orders, BOM-only input and an odd trailing byte.

### Desktop redesign

- Rebuild the desktop around a light icon sidebar, rounded workspace, searchable conversion presets, large drop area, compact file cards and a separate queue.
- Group the existing editing tools into a navigable tool gallery and move runtime details into Settings.
- Add folder import, HEIC/HEIF input with ImageMagick/libheif, and a runtime-informed UI/feature inventory.
- Introduce a shared design system (`crates/ui/src/theme.rs`): neutral tokens with one accent, DM Sans SemiBold/Bold static instances for hierarchy, and reusable buttons, chips, segmented controls, cards, form rows, badges and empty states.
- Restyle every Toolkit page on that system: grouped labelled sidebar with an engine-status card, Convert quick-start cards and dashed drop zone, File tools sections, editor breadcrumbs and form cards, Batches/Profiles/Plugins cards, and Settings paths shown relative to `~`.
- Bring the Video Agent window onto the same light theme with a numbered step bar, budget meters and tone-coded banners; all consent, budget and verification wording is unchanged.
- OGG output falls back to FFmpeg's built-in (stereo) Vorbis encoder when the FFmpeg build lacks `libvorbis`, as current Homebrew builds do.
- Add dark mode: a runtime light/dark palette that follows the system appearance, with a System / Light / Dark choice in Settings that is saved and shared by both windows. Re-apply the palette when eframe swaps in stock visuals after a macOS theme change.
- Give both windows real app icons (window, Dock and the local `.app` bundle's `.icns`).
- Drop files on any page (with a full-window drop overlay naming the destination), `video-toolkit open <files…>` to open the desktop with files loaded, and keyboard shortcuts: ⌘1–⌘7 pages, ⌘O add files (Ctrl elsewhere).
- Replace egui's checkboxes and radios with design-system controls (accent fill, animated check, focus ring); add icon buttons and key-cap hints.
- Fix layout bugs found at minimum window sizes: a wrapping row that widened the Convert column, nested lists collapsing to 64 px, the File tools narrow split, truncated quick-start cards and the Agent header overflowing at 980 px.
- Show missing engines' install commands with a Copy button; Batches settings, Profiles forms and the Agent evidence grid now use the shared form and layout components.
- Test palette contrast (WCAG ratios for both appearances), which raised the light-mode danger colour to meet 4.5:1.
- Add an opt-in `VTK_SCREENSHOT`/`VTK_PAGE` capture hook (sizes, themes, simulated drags and `%03d` frame recording) for refreshing documentation screenshots and the README tour GIF, and refresh `assets/video-toolkit-ui.png`.

### Desktop workflow

- Add a ⌘K (Ctrl+K) command palette over pages, actions, output formats, file tools and editors: word-order-independent fuzzy matching with highlighted matches, recent commands first (saved between launches), shortcut hints and full keyboard control. A Search field at the top of the sidebar opens it; `/` focuses the Convert tool search, and ⌘↵ starts a conversion.
- Show thumbnails, resolution and duration for selected files and queued jobs, made in the background by a new `file_conversion::preview` with the conversion input restrictions, per-call timeouts and no files written beside the input.
- Estimate the queue's time left from the work done, show overall progress in the window title, and report each verified file's size change plus the batch total and elapsed time.
- Add toast notifications that pause on hover and while the window is in the background: queue results with a **Show in Finder** action, copied paths and install commands, engine checks, profile loads and errors. Finished queues bounce the Dock icon when the window is not focused.
- Reveal outputs with the platform's own action (Show in Finder, Show in Explorer with the file selected, or the folder on Linux), add Open and Copy buttons, and share one process helper across Convert, File tools and the Video Agent.
- Draw ⌘ and ↵ in shortcut hints as vector glyphs that match the UI type, and add icons for status, copy, open externally, time and appearance.

### Local file conversion

- Extend the existing repository with a shared `file_conversion` core, preserving editing tools and the human-reviewed Video Agent.
- Add local video/audio transcoding and audio extraction through FFmpeg, and raster conversion through ImageMagick 7, with 13 output formats.
- Add the default Convert files desktop with multi-file selection, drag-and-drop, background sequential queues, progress, per-file errors and cancellation.
- Add `convert` and `doctor` CLI commands plus a tools-only MCP stdio adapter with explicit allowed folders, progress and request cancellation.
- Validate output streams, dimensions, duration where known and full decode; publish temporary output without replacing existing files.
- Add synthetic real-tool integration tests and a static REA study of the reference application's UI, registry and architecture, with a separate implementation/coverage comparison.

### PDF, subtitle, document and download workflows

- Add a shared `file_workflows` engine with 15 registered operations, used by desktop forms, `workflow`/`workflows` CLI commands and MCP discovery/execution.
- Implement PDF merge, split, selected-page rotation, compression, text watermark, metadata, PNG/JPEG page rendering, searchable text extraction and ordered images-to-PDF, including HEIC/HEIF input.
- Add subtitle conversion, timing shifts, FPS retiming and cleaning for eight timed formats, with TXT/CSV/JSON export and explicit text/timing preservation limits.
- Convert TXT, Markdown, HTML, DOCX, RTF, ODT, EPUB and searchable PDF into TXT/Markdown/HTML/DOCX/PDF/EPUB through a sanitized semantic document pipeline; rebuild layout rather than promising exact pagination.
- Add direct HTTP(S) downloads and media-link retrieval/extraction, with byte limits, cancellable subprocess cleanup, completed-transfer checks and full decode for downloaded media.
- Validate staged output structure before no-clobber publication; reject collisions and remove unpublished files on errors or cancellation. Include source stems in single-input PDF output names so different-source jobs can share a batch destination. Install optional dependencies through `scripts/setup-file-workflows.sh`.
- Pass the three real PDF/document integration tests, including the 48 input/output document combinations, source preservation, resource rejection and public publication/no-overwrite behavior; render and inspect representative PDF/DOCX pages.
- Extend CI to install the PDF/document runtime and run loopback download tests; explicitly run the HEIC-dependent PDF test on macOS alongside the existing media/image real-tool checks. General data conversion, persistent queues, more image editing/formats and natural-language file planning remain future work.

### Bounded preview-driven feedback

- Add opt-in, agent-task-scoped versioned JSON responses and offline capability discovery while preserving legacy command behavior.
- Render bounded, unapproved whole-plan FFmpeg previews with plan/media fingerprints, objective checks, published bundle metadata and a persistent local trajectory.
- Add offline `iterate` for the current draft and explicit candidate plans within three attempts per invocation and eight previews per task; this mode never calls a model, rewrites the task plan or approves/exports automatically. Semantic quality remains unevaluated.
- Add a separate, explicitly consented `smart-iterate` loop: extract actual rendered-result JPEGs, obtain typed OpenAI reviews, validate source-evidenced revisions and re-render within three rounds and the existing shared task budgets. Model verdicts are sparse-image self-assessments, not formal semantic scores.
- Add native feedback controls and `smart-status` / `smart-adopt`; explicit adoption preserves the actual model proposal provenance, creates a new revision and revokes approval. No feedback command automatically approves or exports.
- Journal received review results before accounting settlement so recovery can reuse them without another request; keep interrupted unknown usage charged. Recover the preview-start/history write window conservatively, without refunding attempts or claiming partial-encoder recovery.
- Keep strict source/output evidence binding, distinct source versus nominally mapped preview timestamps, known-unsent refunds, bounded no-progress termination and simulation-versus-production labeling.
- Document the pinned CLI-Anything source study, independent design implementation, security differences and unchanged public-binary license gate.
- Prepare source preview r3 and refresh README/Profile links. Preserve two real Luna feedback development runs (five calls): both rendered revisions, neither reached acceptance; no candidate was automatically adopted or exported.

### Experimental source preview: 2.2.0-rc.1

- Add a native Video Agent workflow for local inspection, actual-PTS samples, bounded OpenAI vision proposals, human editing, digest-bound approval and verified MP4 output.
- Add private persisted tasks, source/output integrity checks, cancellation, deadlines, model-budget reservations and stage/shard recovery without silent overwrite.
- Keep the original toolkit GUI and CLI; add `video-toolkit agent`, diagnostic `agent-task` commands and a dedicated `video-agent` app entry point.
- Add real media/audio/low-FPS/VFR recovery tests, a frozen public-material evaluation protocol, truthful manual GUI evidence and a local Mac candidate packer.
- Collect dependency and embedded-font notices, with six original-text gaps explicitly unresolved before public binary distribution.
- Add genuine two-source manual desktop export/playback evidence, including silent-to-audio ordering; preserve an additional exact upstream copyright/reference header without treating it as complete license terms.
- Reserve bounded execution steps durably, charge abandoned bounds once on reopening, keep exhausted tasks viewable without verification authority, and test real process-kill recovery. This is accounting/admission control, not an OS quota.
- Add configurable 1–4 local frame workers to initial and follow-up sampling, with shared batch deadlines, single-writer publication, cancellation/draining, actual-PTS deduplication and real child-process overlap records. Cloud calls and ordered export remain sequential; no proportional speedup is claimed.
- Add read-only frozen-task evidence capture and randomized pending A/B review material, separating private role mappings, initial proposals, human edits, unknown usage and failure records. No model request or semantic score is generated; local records remain unattested.
- Migrate the user-approved default to GPT-6 Luna and retain seven genuine development calls: three legacy-model rejections, two Luna observation requests, a Luna citation rejection and a structurally validated 25-second draft. The user's subsequent first-clip rejection, exact-revision approval and verified 20-second export are recorded separately; formal semantic comparison remains pending.
- Publish the actual user-edited demonstration MP4 and native verified-output screenshot with CC BY 3.0 attribution. Preserve the original draft and failures; do not treat the edited result as an initial-draft quality score or continuous screen recording.
- Withdraw the first Agent source preview and correct three test-only Unix process-group signals with explicit operands, exact owned-group identity checks and cleanup before PID reaping. See [test-process safety](docs/test-process-safety.md); no affected test is skipped.
- Publish source-only preview r2 with refreshed README/Profile presentation. Public Agent binaries remain blocked by unresolved dependency license texts; this is not a completed AI-quality or license-compliance acceptance.

## [2.1.0] - 2026-10-14

### Added

- Architecture-specific release archives for Linux x86_64, macOS Intel, macOS Apple Silicon, and Windows x64, with installation notes, build manifests, and SHA-256 checksums.
- Release archive verification, executable smoke checks, and version-tag validation before publication.
- Prebuilt installation instructions, platform runtime prerequisites, and checksum verification examples.
- Validated profile-driven batch execution for all five built-in operations in the CLI and desktop app.
- Portable profile storage via `--profiles-dir`, editable desktop defaults, and per-run CLI overrides.
- Profile workflow tests covering storage round-trips without FFmpeg and real media processing.
- Shared output-container selection for desktop and CLI clip, split, and batch workflows.
- Real FFmpeg CLI integration tests that probe generated containers, codecs, and audio sources in CI.
- A redesigned desktop shell with grouped navigation and FFmpeg status.
- Semantic timestamp and forward-range validation with regression tests.
- Cross-platform CI, issue templates, contribution guidance, and security policy.
- A project screenshot and complete quick-start documentation.

### Changed

- Restored the project version to the existing v2 release line after the repository polish work.
- Updated CI, artifact, and release actions to the current Node.js 24-based runtime.
- FFmpeg availability is checked once at application startup instead of once per frame.
- GIF background transparency now uses valid GIF89a graphic control extensions.
- The package metadata and binary name are normalized to `video-toolkit`.

### Fixed

- Unix release archives preserve executable permissions by packaging binaries before artifact upload.
- Release builds use supported macOS runners and explicit Rust targets instead of the retired macOS 13 runner or implicit host architectures.
- Windows release packages use ZIP archives instead of requiring users to extract a Unix-style tarball.
- `batch with-profile` processes its inputs instead of printing a placeholder and reporting success.
- Profile saves, edits, and imports validate runnable parameters before storage; regex whitespace and saved settings are preserved.
- Profile names cannot traverse directories, JSON identity is checked on load, and updates/renames preserve creation dates and existing profiles on failure.
- GIF optimization starts from the requested FPS and width; GIF batch transparency honors backup settings and preserves the first original backup.
- Missing inputs and discovery errors fail before processing instead of being silently skipped.
- All six CLI `--format` options now select output extensions, compatible codecs, and an explicit muxer.
- Audio/video merging always uses the specified audio source instead of FFmpeg's automatic stream selection.
- Batch splitting includes the source filename to prevent different sources overwriting the same five slices.
- Batch media discovery accepts every supported video container, deduplicates repeated sources, and rejects conflicting output names before processing.
- Merger output extensions are inferred or validated before processing, and input files cannot be overwritten by the merger.
- Clipping validates every requested range before creating outputs.
- Batch commands no longer have colliding short flags, and custom encoding arguments accept codec flags beginning with a hyphen.
- Profile-system tests use isolated temporary directories and no longer race in parallel CI runs.
- Invalid or reversed clip ranges are rejected before invoking FFmpeg.
- GIF transparency processing preserves the required `0x3B` file trailer.
- The workspace builds cleanly with Clippy warnings treated as errors.

[Unreleased]: https://github.com/Alaneel/video-toolkit/compare/v2.1.0...HEAD
[2.1.0]: https://github.com/Alaneel/video-toolkit/compare/v2.0.0...v2.1.0
