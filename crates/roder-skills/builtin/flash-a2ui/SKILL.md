---
name: flash-a2ui
description: Render inline charts and interactive cards in Roder Flash with A2UI 1.0.
exposure: direct_only
---

Use this for inline visuals in Flash replies. Respect requests for code, files, a specific format or changes to an app. Use real data with units. Ask for missing values.

Write strict JSON in a fenced `a2ui` block in the final answer. Each block is an independent document. Use version 1.0 and a component named `root`. Replace the sample data below. Do not include HTML, scripts or JSON comments.

## Bar chart

Use string categories, numeric measures and series names matching the data keys. Flash draws unstacked bars up to 48 values. Other chart types and larger series display as tables.

```a2ui
{"version":"1.0","createSurface":{"surfaceId":"latency","catalogId":"copilotkit/standard@1","components":[{"id":"root","component":"Chart","chartType":"bar","title":"Latency (ms)","xKey":"stage","series":["ms"],"data":[{"stage":"Before","ms":42},{"stage":"After","ms":18}]}]}}
```

## Interactive card

Reference child IDs in the same surface. Bind TextField or CheckBox values to the data model with `@path`. Button events draft a message for review. Wait for the user to send it before acting.

```a2ui
{"version":"1.0","createSurface":{"surfaceId":"plan","dataModel":{"name":"Studio"},"components":[{"id":"root","component":"Card","children":["name","choose"]},{"id":"name","component":"TextField","label":"Plan","value":{"@path":"/name"}},{"id":"choose","component":"Button","label":"Choose","onClick":{"event":{"name":"choose","context":{"plan":{"@path":"/name"}}}}}]}}
```
