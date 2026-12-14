# Roder downloads

The Worker handles the homepage and installer routes on dl.roder.sh. Keep these
routes narrow so R2 continues to serve existing archives under /latest/ and /desktop/.
Browsers get the setup page at /. Curl and Wget get the CLI installer there.
Use /install for a script independent of user agent.

Run `npm ci`, `npm run check`, `npm test -- --run` and `npm run dev` here.
Check the assembled installer with `curl -fsSL http://localhost:5173/install/both | bash -s -- --dry-run`
using the port printed by the dev server.

Run `npm run deploy -- --dry-run` before `npm run deploy` with Cloudflare access
to the roder.sh zone. Redeploy when the embedded scripts in scripts/install-arch.py
or scripts/install-roder.sh change. They resolve package versions at install time.
The Mac zip redirect falls back to a known notarized build if GitHub is unavailable.

Windows browsers default to Flash. `/install/windows.exe` redirects to the most
recent stable Flash release with an uploaded, nonempty `Roder-Flash-Setup-x64.exe`.
It returns 503 with a five-minute retry interval if no installer is available.
The release workflow deploys the Worker after publishing the first installer.
Run **Roder downloads site** manually to redeploy later changes from master.
