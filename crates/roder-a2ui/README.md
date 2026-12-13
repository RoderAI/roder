# roder-a2ui

A native [Roder](https://roder.sh) GPUI renderer for [CopilotKit v2 surfaces](https://docs.copilotkit.ai/v2/generative-ui/a2ui).
It accepts **A2UI 1.0 only**. The renderer has no dependency on the Roder
daemon, terminal UI or a browser.

## Try it

Run `cargo run -p roder-a2ui --example gallery` to open the
[workshop planner](examples/planner.jsonl). Change the guest count or lunch
option and click **Create estimate** to see the resolved action. Supply
`-- /path/to/example.jsonl` to preview another document.

In Flash, a reply can contain a fenced block like this one.

```a2ui
{"version":"1.0","createSurface":{"surfaceId":"plan","dataModel":{"name":"Studio"},"components":[{"id":"root","component":"Card","children":["name","choose"]}]}}
{"version":"1.0","updateComponents":{"surfaceId":"plan","components":[{"id":"name","component":"TextField","label":"Plan","value":{"@path":"/name"}},{"id":"choose","component":"Button","label":"Choose","onClick":{"event":{"name":"choose","context":{"plan":{"@path":"/name"}}}}}]}}
```

Each block owns a document. A component named `root` anchors each surface.
A later `updateComponents` replaces definitions by ID. An `updateDataModel`
writes at a JSON Pointer, and `deleteSurface` removes that surface.
Edits to bound values take precedence over incoming data. When a snapshot
replaces a list with local edits, the renderer keeps the edited list because
array positions alone cannot identify reordered rows.

## Embed in GPUI

```rust
use gpui::{AppContext, Context, Entity};
use roder_a2ui::{Action, Document, SurfaceView, Theme};

fn create_view<T: 'static>(
    source: &str, cx: &mut Context<T>,
) -> anyhow::Result<Entity<SurfaceView>> {
    let document = Document::from_json(source)?;
    let view = cx.new(|_| SurfaceView::new(document, Theme::default()));
    cx.subscribe(&view, |_, _, event: &Action, _| {
        // Hand event.message and optional event.data_model to the host.
        println!("{}", event.message["action"]["name"]);
    }).detach();
    Ok(view)
}
```

- Use `Document::apply(&value)` for one operation, an array, or
  `render_ui` arguments with an `operations` array. A batch commits atomically.
  Activity snapshots and append-only operation deltas are also supported.
- For streaming JSONL, pass the unconsumed text to `append_json(text, true)`.
  Discard exactly the returned byte count and retain the rest for the next
  chunk. Finish with `append_json(tail, false)` to reject a truncated frame.
  The view exposes the same methods with a GPUI context for live updates.
- Subscribe to `Action` for user events. The 1.0 message includes surface
  and source IDs, an event name, timestamp, resolved context and optional
  `userMessage`. The separate model snapshot is present only when the
  surface requested `sendDataModel`. Local `setData` changes stay in the view.

## Rendering scope

The renderer handles the 1.0 basic catalog and a native subset of
[standardUI](https://docs.copilotkit.ai/v2/generative-ui/components/standard-catalog)
(`copilotkit/standard@1`). This includes layouts, templated lists, tables,
tabs, dialogs, form controls, validation, Markdown, bar charts, inline
raster images and basic SVG shapes. Bindings use `@path` and `@call`,
including bounded calculations and series. Formatting uses English conventions.

Remote media opens via explicit web links. Maps list locations, complex
charts show tables, and math and shimmer content render as text. The
renderer does not execute HTML, scripts or arbitrary host functions.
Unknown catalogs and unsupported components return an error. Input size,
tree depth, rendered items and decoded image sizes are limited.
