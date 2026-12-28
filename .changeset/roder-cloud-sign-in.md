---
roder: minor
roder-api: minor
roder-app-server: minor
roder-ext-roder-cloud: major
roder-extension-host: patch
roder-protocol: minor
roder-sdk-python: minor
roder-sdk-typescript: minor
roder-tui: minor
---

# Sign in to Roder Cloud from the browser

`roder auth login roder-cloud`, `/auth roder-cloud` and Accounts in Flash now sign in through your browser and load the models on sale. App-server clients can call `auth/roder-cloud/login`, `status` and `logout`.

Roder Cloud turns now stream and can call tools, use images, reason and run at the `fast` and `ultrafast` service tiers. The built-in `roder.cloud/*` model names are gone, because the list comes from the service, and no base URL needs to be set.
