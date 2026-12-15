## 0.3.7 (2026-12-15)

### Features

- Inspect an indented Chrome page outline, target controls by role and accessible name, reload a tab, and wait for visible or hidden elements in Flash.

## 0.3.6 (2026-12-14)

### Features

- Use Chrome captions, staged uploads, site downloads, and optional history and bookmark access from Flash.

### Fixes

- Show Chrome actions and the latest visible tab preview in Flash. Start Chrome in Control mode and respect the extension's site permissions.

## 0.3.5 (2026-11-27)

### Fixes

- Fix every `cargo clippy --workspace --all-targets -D warnings` error. The fixes are behavior-preserving lint cleanups (collapsed `if let` chains, removed no-op conversions, derived `Default`s, test modules moved after the items they test). Targeted `#[allow]`s with reasons cover wire types and const table constructors.

## 0.3.4 (2026-11-27)

### Fixes

#### Keep Chrome pairing stable across Roder instances

Automatically assigned fallback ports on secondary Roder instances no longer
replace the saved browser-pairing endpoint. Explicitly pinned listeners retain
their existing endpoint-selection behavior.
Desktop browser tools identify an empty browser explicitly and create a real new
tab on CDP backends that support it. Electron's unsupported tab-creation response
now explains how to open the Browser pane or connect the Chrome extension.

## 0.3.3 (2026-10-30)

### Fixes

#### Read browser observations as shared semantic trees and changes

Group visible controls and table cells under page landmarks, forms and lists, show focus and state, and
return changes after actions instead of repeating every control. Explicit looks
recover the full viewport snapshot. Keep geometry in structured evidence and retain page
text, secret scrubbing, stable refs and conservative truncation markers.

Bound hosted Jev requests against both the request and per-question context
limits after prompt and image expansion. Offer additional text and target pages
on demand, preserve safety questions and original action identities, and retain
usage across context reads and bounded repacking.

Use the same semantic row contract, change detection and renderer in native Jev,
Decisions and direct browser tools. Parent handoffs expose refs accepted by
`jev_tab_*` and seed the next action diff without an extra look.

Read direct browser text from the visible viewport, including passive paragraphs
and scroll-panel clipping. Keep bounded, source-linked observations across a
single Jev delegation and return them to the parent, so a multi-page task need
not be repeated through manual tools. Page retained evidence through the same
request-budget controls as current text.

Do not turn an uncertain repeated click into a successful completion claim.
Suppress the duplicate action, report `uncertain_repeat`, and let configured
fallback continue unmet requirements in the same delegation with retained evidence.

Preserve bounded historical page text during fallback compaction and return the
fallback's prose findings before action traces, rather than discarding research
facts and shortening the final answer to a status line.

Add bounded document-text reads to `jev_tab_look` for research without repeated
scrolling. Keep secret scrubbing before pagination and the viewport baseline
unchanged. When automatic recovery is available, use a 12-action native budget
unless the operator sets `JEV_MAX_ACTIONS` explicitly.

Offer paginated rendered document reads inside the native decision loop. Replan
once after an uncertain repeated navigation, retaining the stricter stop for
consequential actions. Revalidate an exact navigation target after a stale
observation without another model call only when its identity, destination,
context and form state remain unchanged. Record bounded field-level freshness
and recovery diagnostics, and accept a bounded requirements checklist for
multi-part tasks. Add a live one-tool fallback/hand-back experiment without
changing the default fallback policy.

In explicit research mode, preload bounded document text on arrival, prioritize
main content while retaining the rest of the rendered document, and advance the
caller checklist one requirement at a time. Record each completed requirement as
a driver claim with its available evidence sources. Research completion checks
document identity; interaction completion retains full observation freshness,
and explicit success predicates still apply.

## 0.3.2 (2026-10-29)

### Fixes

#### Keep the browser viewport stable during screenshots

Direct CDP screenshots no longer temporarily shrink and restore the page on
Retina displays. Capture the existing viewport and resize the returned image
locally, preserving one image pixel per input coordinate and secret-field masks.

#### Keep Jev screenshots from resizing visible Chrome windows

Jev now uses a windowed browser's natural viewport and display scale instead of
forcing a fixed non-Retina viewport. Its screenshots share the direct CDP image
normalization, keeping CSS coordinates accurate without resizing Chrome during
capture. Headless Jev sessions retain their fixed viewport.

## 0.3.1 (2026-10-28)

### Fixes

- Allow navigation and page evaluation in assist mode through Roder Desktop's integrated browser, while retaining observe-mode and paired-extension restrictions.

## 0.3.0 (2026-10-27)

### Breaking Changes

#### Release a coherent runtime API compatibility boundary

Adopt explicit shared-read/exclusive/coordinator scheduling, typed custom-provider
capabilities, and owned worktree metadata. Rust integrators must update
ToolExecutor implementations to execution_mode and initialize the new public
configuration and ownership fields.

Release the shared API's reverse dependency closure together so older consumers
cannot resolve patch-compatible packages that expose incompatible API types.
The CLI package also exports a Rust library, so its compatibility release is
0.4.0. Existing command-line use remains supported.

## 0.2.4 (2026-10-16)

### Fixes

#### Bring a headless tab to the front before its screenshot

Headless Chrome can leave `Page.captureScreenshot` waiting for a frame that an idle page never draws, so the screenshot timed out. A headless session now calls `Page.bringToFront` before each capture.

## 0.2.3 (2026-10-10)

### Features

#### chrome tools return outcome-first results, a working chrome_select, and a safer native computer

- `chrome_select` now works on the Roder Desktop browser: `{tabId?, ref?, selector?, value}` with `value` required and exactly one of `ref` or `selector`. The option matches by value, then by visible text, and a miss lists the options. A disabled, ambiguous or non-select target is refused, and a page that restores the old value is reported as a failure. The shared direct select (also used by `jev_tab_select`) matches value before text, refuses ambiguous and disabled options, and sets `is_error` when the page puts the old value back.
- `chrome_page_text` and `chrome_highlight` answer "not supported on the Roder Desktop browser" instead of "not connected".
- `chrome_*` snapshot, navigation and page-action results on the paired extension render as an outcome line, then controls (marked new or changed), then text, within the 24,000-character cap. Text is cut first and controls last, with counts. A snapshot of only some sections says which it did not read and does not replace the fuller page used for the next outcome. When an extension build returns an action reply without an observation, one `page/snapshot` is taken after 150 ms. `chrome_page_snapshot` no longer lists the `boxes` include.
- Desktop `chrome_click`, `chrome_type`, `chrome_keypress`, `chrome_scroll` and `chrome_select` lead with the untrusted-content label and the same outcome sentence, and the Desktop look marks text it cut.
- Native computer batches return `computer_notes` (page, HTTP status, new tab, dialogs, remapped chords, actions that did not run). Every batch carries a screenshot, with a placeholder when none can be taken. Ctrl editing chords are sent as Cmd on Mac pages, a batch stops after a navigation or new tab, and dialog text is scrubbed of typed secrets.
- Covered-target errors from the `chrome_*` tools on the Desktop browser, and from direct type, no longer suggest pressing at x/y coordinates, which those tools cannot do. They point to closing the cover, scrolling, or choosing another target. The cover's name is scrubbed, put on one line, stripped of its own quote marks and capped at 60 characters.

### Fixes

#### chrome results are line-budgeted, covered-focus names are scrubbed, failure headers are honest

Scrubs and caps the cover name in the keyboard covered-focus refusal, and scrubs the focused control's label. Extension and Desktop page results are budgeted by lines (150) as well as characters (18,000), with the outcome line first and omitted counts visible. A batch where only cleanup fails says "all N actions completed, cleanup failed", and a refused batch is worded honestly. The oversized observation and notes tests are split by behaviour.

## 0.2.2 (2026-10-01)

### Features

#### Preserve browser observations and execute Desktop input through CDP

Keep screenshot text and original resolution in Responses tool replay, including
when older images are removed to fit the request budget. Attach Chrome extension
screenshots to the model input. Use stable document-scoped refs, real CDP input,
validated typing targets, isolated script state, and explicit action failures in the Desktop fallback.
Isolate browser-use servers by thread, serialize actions with fresh page state,
and stop the owned process tree when an in-flight tool is cancelled. Cover
browser observations and permission rejection through the ACP transport.
Give each browser-use server a private profile and file directories, enforce
optional operator navigation ceilings, and bound agent steps. Preserve Desktop
tab identity across enumeration changes. Release held input and screenshot
masks on cancellation or failure, including sessions retained by their owner.

Cancel a pending Chrome bridge command on dispatch timeout or dropped futures,
and label the paired extension action observations as untrusted page data.

Support optional caller-defined Jev completion conditions checked against fresh
UI state. Reject premature model DONE and permit bounded fallback recovery;
report unverified model completion explicitly when no conditions were supplied.

#### Native OpenAI Responses computer use

Register the native `computer` tool for an explicitly bound CDP browser, execute
ordered action batches with retained per-thread sessions and cancellation
cleanup, and return original-detail `computer_screenshot` observations through
`computer_call_output`. Preserve native call identities through transcript
replay, WebSocket continuation, and ACP tool updates. Include an independent
real-browser protocol eval and a live OpenAI eval runner.

Accept the native API's nullable mouse modifiers. Initialize TLS and large
worker stacks in the live runner, preserve call execution order in its trace,
and independently verify the final browser UI and masked screenshot.

### Fixes

#### Validate native browser registration and recover failed input cleanup

Declare the native computer tool in Chrome's extension manifest, reserve its
name from external function tools, and reconcile cancelled cached sessions.
Retry failed input releases before reusing a session and attempt all key, mouse,
and screenshot-mask cleanup independently. Scrub overlapping secrets and every
nested element observation. Reject malformed Desktop origin and tab settings,
check origin scope before resolving targets, and disable arbitrary eval under
an origin ceiling. Honor the configured eval provider endpoint, validate native
compaction, preserve generic image-reopen guidance, and accept documented empty
Jev completion conditions and sparse serialized controls.

#### Allow the native computer eval to run in a visible Chrome window, navigate from

a demo start page to the form, and keep its final page open for inspection.

## 0.2.1 (2026-09-29)

### Features

#### When Jev cannot progress, Roder's full browser tools go on in the same tab

Jev acts only on the controls its snapshot offers, with a small action
vocabulary. When a run ends because of that (the model answered BLOCKED,
three steps changed nothing, its targets stayed covered, the page offered
nothing Jev can act on, or its budget ran out), Roder now falls back to its
own direct CDP tools on the same tab, with its cookies and page state, as
`JEV_FALLBACK` says:

- `auto` (default): `jev_browse` runs a bounded loop driven by the session's
  model (or `JEV_FALLBACK_MODEL`, at `JEV_FALLBACK_REASONING`, default low)
  with look, screenshot, click at a ref or x/y, hover, drag, type, any key,
  scroll, select, navigate and wait, and returns one result: the call's end
  state, Jev's own status as `jev_status`, and `drivers` with each driver's
  steps, model calls, time and tokens. `JEV_FALLBACK_MAX_STEPS`,
  `JEV_FALLBACK_MAX_SECONDS` and `JEV_FALLBACK_MAX_TOKENS` bound it.
- `handover`: the result tells the caller the full tools work on this same
  tab, names them (`jev_tab_*`) and the tab, and says where Jev stopped.
  `auto` hands over too when no model can drive it or it also fails.
- `off`: Jev's result as before.

It never runs after `needs_input`, `needs_confirmation`, `access_denied` or a
page that did not load, and it inherits Jev's rules: the allowed origins, the
irreversible-action gate (stricter, with no model to clear a shortlisted
control, and stopping any press into another site's frame), approvals and
policy modes, cookie banners refused but never accepted (untouched with
refusal off), a covered control never pressed (by a click or by Enter or
Space while it has focus), secrets never read and reported as `[secret]`,
screenshots with filled secret fields blacked out and withheld while a typed
secret shows, and page content marked untrusted.

The `jev_tab_*` tools are registered with `jev_browse` and drive only the
thread's Jev tab, under the session's lock. `roder-ext-chrome` makes its
direct CDP toolset public as `roder_ext_chrome::direct` (a `DirectSession` on
a tab by endpoint and target id, a `DirectGuard` for the owner's rules,
`direct_tools` to bind it as model-facing tools, and the shared `devtools`
helpers Jev's own connection now uses); Roder Desktop's integrated browser
fallback goes through the same client and gains a screenshot.

Jev also uncovers a covered target before giving up: Escape, the covering
layer's own close control, or a press outside it, then the action goes ahead
in the same step. Escape and Enter are sent without a native key code, which
on macOS made Escape open Chrome's "About Chrome" page from a shown tab.

Breaking: `JevExtension` is a struct (`JevExtension::new()`,
`with_inference_engines`); `JevToolContributor::new(engines)`;
`JevActOutcome` and `JevActionRecord` gain `uncovered`; `JevRunResult` gains
`stop_cause` (the new `JevStopCause`).

## 0.2.0 (2026-09-26)

### Breaking Changes

#### Release the Responses loop and Codex patch parity improvements as Roder 0.2, including dependent crates built against the new shared API. Isolate config-dependent tests from process environment and saved authentication. Update shell-include coverage to the current Plan process policy.

Breaking change: apply_patch accepts only the canonical patch argument and Codex patch syntax. Crate consumers must rebuild against the new shared API versions.

## 0.1.2 (2026-09-26)

### Features

#### Make the Chrome browser bridge usable end to end

Everything the browser extension can do is now reachable from a JSON-RPC client
and from the model, and the host's permission mode actually reaches the browser.

App-server methods: `chrome/tabs/open`, `chrome/tabs/close`, `chrome/tabs/group`,
`chrome/page/getText`, `chrome/debug/attach`, `chrome/debug/detach`,
`chrome/recording/start`, `chrome/recording/stop`.

Model tools: `chrome_tabs_group`, `chrome_page_text`, `chrome_highlight`,
`chrome_select`, `chrome_debug_attach`, `chrome_debug_detach`.

`chrome/enable` and `chrome/setMode` now push the mode to the extension as a
`session/mode` command. Previously the host recorded the mode locally while the
extension stayed in its own mode, so `chrome/setMode { control }` left every
click, keystroke and navigation refused by the browser side. The mode can only
narrow what runs; the extension's user-set capability ceiling and its per-origin
site permissions are unchanged.

`chrome_page_snapshot`'s `include` schema advertised a non-existent `aria`
section and omitted `text` and `controls`, so a model following the schema got a
snapshot with no page text and no interactive elements. It now matches the
extension: `text`, `controls`, `forms`, `iframes`, `boxes`.

Also restores the sorted order of the method manifest, which
`thread/set_ultra_mode` had broken.

#### Return browser content to the model, not just "ok"

Every `chrome_*` tool set its `ToolResult::text` to a fixed
`"chrome <kind> ok"` and put the real payload in `data`. The runtime feeds
`text` to the model and keeps `data` for the UI, so the model never saw a tab
list, a page snapshot, page text, console output, or network metadata — asked to
read an element it would either report a plausible-looking wrong value or
complain that "the chrome tools keep returning just ok". Both were observed
end-to-end against a real browser.

Tool text now carries the result, keeping the untrusted-content note in front of
page-derived payloads. A screenshot is summarized instead of inlining megabytes
of base64, and an oversized result is truncated with guidance to narrow the
request.

`chrome_page_text` also takes an optional `selector`, `ref`, or `text` target.
Whole-page text is a single flattened blob with no element boundaries, so
"what does #out say?" was unanswerable; it now reads just that element.

## 0.1.1 (2026-06-15)

### Fixes

#### Package-specific registry READMEs

Add package-specific README files for every Cargo crate, ensure npm and PyPI package READMEs link to roder.sh, and tighten the registry README verifier to require package-local documentation.

#### Registry README metadata and publish checklists

Ensure Cargo crates inherit the workspace README, document npm and PyPI publishing steps in package READMEs, and add a registry README verifier for future publishes.
