---
roder: patch
roder-api: patch
roder-app-server: patch
roder-config: patch
roder-core: patch
roder-ext-gemini: patch
roder-ext-google-images: patch
roder-ext-openai-images: patch
roder-ext-vertex: patch
roder-extension-host: patch
roder-protocol: patch
roder-skills: patch
roder-tui: patch
roder-sdk-typescript: patch
roder-sdk-python: patch
---

# Choose the image model from the menu, and update Gemini

Ctrl+P has a new "Image model" screen with every OpenAI and Google image model. Your choice is saved and applies to running threads, and Roder uses it unless you ask for another model. If the provider has no API key yet, you can paste one there.

- Google images now default to Nano Banana 3, with sizes up to 8K and transparent backgrounds. Nano Banana 2.1 and Nano Banana 2 Lite are new too.
- Gemini and Vertex AI add Gemini Helium (the new default), Neon, Carbon, Hydrogen, 3.6 Flash and 3.5 Flash-Lite. Gemini 3.5 Flash, 3.7 Flash, 3 Flash Preview and 3.1 Flash-Lite Preview are no longer listed.
- Each Gemini model offers only the thinking levels Google accepts, including `xhigh` where supported.
- Gemini's thinking is shown as it works, and thinking tokens count as output in usage.
- A blocked prompt or an error in the middle of a Gemini reply is reported instead of ending the turn silently.
- The Gemini API key is no longer part of the request URL.
