# Roder Terminal Media Generation

Roder models generated images and videos as provider-neutral media artifacts. Providers can expose generation tools, while app-server clients and the TUI use one artifact contract for metadata, reads, previews, deletion, and later-turn attachments.

## Tools

- `media_generate_image`: create one or more image artifacts with the configured image provider (see `docs/roder-image-generation-providers.md`).
- `media_generate_video`: create a video artifact (deterministic fake only).
- `media_describe`: inspect artifact metadata without reading bytes.
- `media_attach`: convert artifact bytes into an attachment payload.

`media_generate_image` uses the requested provider or `[media.image_generation] default_provider`. Without either it reports a configuration error. Select `fake` explicitly for offline tests only. The base CLI includes `openai` and `google`. Live image generation requires per-provider API keys (`OPENAI_API_KEY`; `GEMINI_API_KEY`, `GEMINI_API_TOKEN`, or `GOOGLE_API_KEY`), and live tests stay opt-in behind `RODER_OPENAI_IMAGE_LIVE=1` / `RODER_GEMINI_IMAGE_LIVE=1`.

## Storage

Artifacts live under `~/.roder/artifacts/` by default. Set `[media].artifacts_dir` or `RODER_MEDIA_ARTIFACT_DIR` to override the store for tests or a controlled profile.

The app-server refuses reads over the configured byte cap and only deletes Roder-owned artifacts.

## App-Server Methods

- `media/list`: return metadata without reading bytes.
- `media/read`: return capped base64 bytes plus metadata.
- `media/thumbnail`: return preview metadata.
- `media/delete`: delete Roder-owned metadata and bytes.
- `media/attachToTurn`: return a `MediaAttachment` and, for images, an `InputImage` data URL compatible with `turns/start` and `turns/steer`.
- `media/image/providers/list`: list image generation providers and models.
- `media/image/generate`: generate images directly into the artifact store.

Events:

- `media/artifactCreated`
- `media/artifactUpdated`
- `media/artifactDeleted`
- `media/previewReady`

## TUI Behavior

Images you attach, images an agent views and images it generates appear inline in the transcript, with Open and Copy buttons beneath them. Click anywhere on an image to open it. Generated images stay visible when a finished turn folds its other tools. Copy puts a PNG on the clipboard and needs `wl-copy` or `xclip` on Linux.

Inline images work automatically in Rex, Ghostty and Kitty, and in foot and other Sixel terminals that report their cell size. Previews are off by default inside tmux. Set `RODER_IMAGE_PROTOCOL` to `kitty` or `sixel` to force a protocol, or to `none` to turn previews off. The `kitty` setting needs a terminal that supports Unicode placeholders.

The TUI has compact media rows that show provider, MIME type, byte size, artifact path, and preview fallback labels. If inline image protocols are unavailable, the preview degrades to metadata and a path. Media palette entries seed `/imagegen` and `/videogen` prompts.

Generated image attachments reuse the existing image attachment path, so providers that support image input receive base64 data URLs.

## Reference Frames

The roadmap reference frames are stored under `roadmap/assets/grok-build-2026-05-16/`, including `media-generation-contact-sheet.png` and `frames/media-generation-02.png`.
