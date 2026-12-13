# Cua desktop integration validation

The native Rust Roder contributor is qualified on Linux x86_64 in Blaxel,
with XFCE/X11, AT-SPI and checksum-pinned Cua Driver 0.34.0. Enable [cua]
in config and bind the thread to a provisioned desktop runner. See
[cua-computer-use.md](cua-computer-use.md) for setup, permissions and app launch.

| Check | Result |
| --- | --- |
| Live model through built Roder public app-server | Passed; exact 6, *, 7, = button sequence with pixel and element clicks plus Escape keypress; actual PNG image blocks in model requests; displayed 42 and independent AT-SPI 42 |
| Native GTK app-owned grader | All 16 input, window, isolation and recovery checks passed |
| Two simultaneous desktop sandboxes | Second app remained untouched; foreign capture and element token rejected |
| Cancellation | Already-started atomic drag completed under its desktop fence; no held button; no late input from abandoned queued worker |
| Cleanup | All three final evaluation sandboxes report TERMINATED |
| Rust Cua | 2 capture/binding tests plus 8 executor/transport boundary tests passed |
| Public ACP | Three Cua wire checks cover approvals, images, runner routing, Plan refusal and failed input retaining its image; full 13-test suite passed serially |
| App-server JSON-RPC e2e | 132 passed, 1 ignored, with live API credentials removed from test process environment |
| Remaining workspace | 3,284 passed, 68 ignored with roder-ext-jev excluded after its fixture failures |
| Provider image/config/registry tests | Passed; Gemini's nullable enum mapping also passed its 19-test lib suite |
| Fixture offline checks | 5 launcher checks and 3 calculation-trace checks passed; earlier feasibility fixture has 6 passing checks |
| Release metadata | Required package changeset present; generated knope config current |
| Formatting | Changed Rust files and git diff --check passed |
| New Cua crate strict Clippy | All targets passed with --no-deps and -D warnings |

Final evidence is committed under
[examples/cua-linux/evidence/2026-10-08](../examples/cua-linux/evidence/2026-10-08/):
actual PNGs, driver observations, tool traces, model image counts, app-owned
graders, sandbox identity and terminal cleanup. The decision model saw only
desktop tools during its calculator task. Neither shell arithmetic nor direct
application-state injection counts as GUI proof. The native primitive fixture
is scripted and records that it does not use a decision model.

The full-workspace run was blocked by four unmodified roder-ext-jev browser
fixtures (450 other Jev checks passed, 9 ignored): keyless_corpus_passes,
typed_secrets_appear_nowhere_a_run_leaves_behind, keyless_session_corpus_passes
and a_reopen_never_loads_a_page_outside_the_operators_origins. Failures included
a CDP Runtime.evaluate send error and incorrect resulting fixture navigation.
The remaining workspace passed separately. An initial process-host cancellation
timing failure passed its isolated retry and the remaining-workspace run.

Global fmt and strict Clippy remain blocked by untouched source: formatting in
hosted/runtime_pool, item_stream, protocol_contract, server and other modules;
Clippy in roder-supergrok-auth/src/lib.rs:294, roder-api catalog constructors
and thread.rs's large enum. Gemini also has existing provider.rs lints at 137
and 276. These files/lines were not changed to repair unrelated work.
An existing native Chrome ACP fixture intermittently read an empty
DevToolsActivePort during concurrent launch; the serial ACP suite passed.

Responses received live model validation. Anthropic and Gemini image replay
are serialization-tested, not live-model qualified here. Gemini's provider
schema converts nullable unions and removes null enum members, matching its
[documented Schema format](https://ai.google.dev/api/generate-content#Schema).

Native Wayland remains unqualified. macOS qualification is recorded below. The public desktop base tag
is mutable: durable deployments should publish a provisioned image and pin its
immutable digest. Generic type_text is limited to ASCII and single-window apps
because of the pinned driver; cua_set_value supports exact Unicode replacement
and dialog fields with readback. Refused and uncertain input is never retried.

## Roadmap 113 acceptance audit

The full XFCE desktop workflow and live viewer are documented in the
[Linux example](../examples/cua-linux/README.md). The viewer reads the screen
through GDK without invalidating Cua capture handles. It binds only to local
loopback, displays frame age/connectivity and has no desktop-input endpoint.

## Full XFCE/X11 desktop qualification

Two owned desktops completed the full GUI workflow through built public
Roder and a live `gpt-5.4` model with only the 13 Cua tools advertised. The
agent launched Thunar and LibreOffice Writer through Application Finder,
navigated the test folders, selected and Shift-dragged a note into Archive,
created a report, saved it as ODT and reopened it through File Manager.
The independent grader confirmed the source was gone, the destination's
SHA-256 matched the seed, and each real ODT contained its own unique marker
and the report heading. Both traces show actual close/open/reobserve order.

Evidence: [first workflow](../examples/cua-linux/evidence/2026-10-08/full-model-a/audit.json),
[repeat workflow](../examples/cua-linux/evidence/2026-10-08/full-model-b/audit.json),
and [native input/recovery](../examples/cua-linux/evidence/2026-10-08/full-input/report.json).
The original reports and real milestone/final PNGs are retained alongside
the current audits. The first workflow made 64 model requests, 63 with images;
the second also received live image blocks. No coding or shell tool was
available to the model, and the read-only graders never created documents.

The repeat initially failed a harness check that required a different native
window identity. LibreOffice had actually closed the document to Start Center
and reopened it in the same window. The corrected checker requires ordered
close, File Manager open and fresh Writer observation. Its offline regression
covers reuse and rejects repeated observations without a real reopen sequence.
The retained original failure is unchanged; the current read-only audit passes
without replaying any GUI input.

The full app profile also passed all 16 native GTK input, window, isolation,
pause/resume, rejoin, driver restart and cancellation checks. Both recovery
desktops reached `TERMINATED`. The first workflow's desktop was retained with
a configured 3-hour TTL for the user's requested live viewing; it was later
retired when the browser desktop replaced it (verified TERMINATED in the browser
evidence). Its original report
explicitly records retention rather than claiming terminal cleanup.

Reliability changes from the exploratory attempts: use a 1920×1080 desktop
so Writer's Save dialog fits; select a file before Shift-dragging; preserve
plain-text driver refusals with their error status; observe current windows
after launch/save/close invalidates an addressed window. A completed input
can still report an after-action capture failure when its target closes.
Inputs are never automatically replayed. The early mini-model/offscreen-dialog
attempt and an unselected Shift-drag attempt did not pass and are not counted.

Qualified app versions: XFCE session 4.16.0, XFWM 4.16.1, Thunar 4.16.10,
Application Finder 4.16.1 and LibreOffice Writer 7.3.7 on Ubuntu 22.04,
with pinned Cua Driver 0.34.0. This proves these measured foreground X11
routes; other toolkits and native Wayland remain separate qualifications.
The mutable base image and apt repository are recorded in the profiles;
durable deployments should publish and pin the provisioned image.

Focused follow-up validation: 18 Rust Cua checks, 16 Linux offline checks,
four shared calculator-trace checks, Python compilation and diff checks passed.

## Original calculator acceptance audit

The completion audit used the committed native feature, current PR state,
actual fixture traces/PNGs, test logs and independent app-owned graders.
The live calculator harness now verifies the exact four-button sequence;
keypress operands alone cannot satisfy that check. This strengthens the
calculator acceptance without changing the qualified desktop implementation.

| Required outcome | Authoritative evidence |
| --- | --- |
| Launch a native Linux app in the owned Blaxel desktop | fixture.py launches Galculator under the installer's actual graphical/D-Bus session prefix; both native reports identify the owned sandboxes and XFCE/X11 backend |
| Public Roder runtime and live model compute 42 | native-model-final/report.json records extension registration, public app-server, successful 6, *, 7, = clicks, real model image blocks and independent AT-SPI 42; final.png visibly shows 42 |
| Window and full-desktop observations | Native specs expose discovery/window/desktop tools; GTK trace records real desktop capture and cursor input; PNG decoding validates dimensions against metadata |
| Click, double/right click, keys/chords, text, drag and scroll | Exact calculator button trace plus all 16 GTK checks; app-owned event grader verifies the primitives, Unicode replacement, dialog and multiple-window targeting |
| Pixels match scaled screenshots and handles cannot cross targets | GTK scaled drag/scroll proof, two-sandbox foreign capture/token rejection, and executor tests for stale, foreign, wrong-window and out-of-image input |
| Coding and desktop tools share the thread's leased runner | Core workspace tool routing includes cua_*; the runtime holds its runner lock/lease across execution and capture; public ACP tests inspect the selected runner command |
| Plan refusal, Default approvals, existing permissive modes | Native policy contributor and executor Plan guard; public ACP tests prove approved actions, observational Plan access and zero input dispatch in Plan |
| Partial state after failure and no automatic input replay | Refusal boundary and ACP tests keep failed status with a fresh PNG and exactly one action dispatch; failed-capture tests revoke grounding |
| Standby/resume, detach/rejoin, crash and cancellation | App-owned GTK checks record successful pause/resume and rejoin, restart refusal plus recovery, cancelled atomic drag with no held button; abandoned-worker test rejects late dispatch |
| Model-visible untrusted observations and bounded images | Live Responses requests contain image blocks; Anthropic/Gemini serialization and ACP wire checks preserve images; Cua results label desktop content untrusted and enforce PNG/response limits |
| Reviewable artifacts and terminal cleanup | Native model and input evidence retain sandbox IDs, pinned driver version, backend, actual PNGs, observations, app graders and TERMINATED status; forwarding records retain counts/statuses without credentials |
| Canonical opt-in extension and release metadata | roder-ext-cua version 0.1.0, config/registry/CLI wiring, setup/API docs, affected-package changeset, passing changeset gate and generated knope config |
| Named roadmap verification commands | Feasibility harness help, Cua tests, Responses image tests, Blaxel runner suite, public ACP/JSON-RPC suites, fixture checks, roadmap validator and diff checks all passed; the remaining-workspace log includes Responses and Blaxel suites |

The reviewed deliverable is draft PR #119. Merging or releasing is outside this
implementation goal. Optional native Wayland qualification remains separate; the macOS extension
is qualified below. Existing unrelated Jev/global-check failures are
recorded above and do not establish a pass for those checks.


## Native macOS qualification

The embedded 0.75.4 backend passed the AppKit fixture on Apple Silicon macOS
27.2.1, including Unicode input, sibling-window targeting, drag cancellation and
stale screenshot rejection. A scripted local Responses endpoint also exercised
the built `roder app-server` through JSON-RPC: `cua_get_window_state` returned
an image, `cua_press_key` delivered Ctrl+Shift+K to the fixture, and the next
request included the after-action image. This was not a live model run.

### Historical signed daemon results (0.34.0)

The explicit `local-macos` backend was exercised on Apple Silicon macOS
26.6.2 with signed CuaDriver.app 0.34.0. The official arm64 archive SHA256 is
`329bcc140c4840a5877e2cfc9f756351eb4a70c2c2d6acf4954751918122c60a`.
Deep/strict codesign verification and Gatekeeper assessment passed. The
app-owned daemon reported Accessibility and Screen Recording granted; its
permission flow verified direct capture. The daemon launches through
LaunchServices and preserves its own TCC identity, including across restart.

| Check | Result |
| --- | --- |
| Live model through public built Roder app-server | Native Calculator exact 6, multiply, 7, equals clicks; pixel and element routes; Escape; actual provider image blocks; final display 42 checked independently with Apple Vision OCR |
| Owned native AppKit oracle | All 17 checks passed: discovery, double/right click, scaled drag/scroll, Unicode typing, exact sibling value, dialog/submission, closed-window capture failure, chord, resize, desktop capture/scaled cursor, cancellation/no held button, cross-thread invalidation, runtime restart and daemon restart |
| Cancelled input and timeout | Worker retains the local desktop fence; after-action observation waits; abandoned version-probe caller does not dispatch input; lost reply blocks further calls |
| Restart | PID-bound stop of the evaluation-owned daemon followed by signed app launch; old pixel handle rejected and fresh window capture recovered |
| Routing/policy | Explicit local backend refuses remote workspace contexts before transport; runner backend refuses unbound local context; Plan refuses input; Default requests approval |
| Public ACP | Six Cua wire checks passed, covering both backends' approvals, images, Plan refusal and partial state on refusal |
| Setup | Pinned installer preserves a matching installation and refuses replacing another version; no TCC database changes or global Roder/CLI replacement |

Evidence is under
[examples/cua-macos/evidence/2026-10-08](../examples/cua-macos/evidence/2026-10-08/).
Only Calculator and owned fixture window PNGs/subtrees are retained. Full
desktop capture and inventory were tested without publishing unrelated
windows, menu rows or desktop pixels. The AppKit oracle is scripted;
Calculator uses a real decision model through the public runtime. The OCR
grader only reads the resulting PNG and never writes Calculator state.

The live test exposed large macOS AX trees spilling capture handles into core
context artifacts. Cua now keeps bounded valid inline JSON with current
handles, while preserving complete structured data and screenshots. Literal
query filtering is documented. macOS `set_value` is an always-background
semantic operation; its canonical cross-platform tool has no delivery-mode
argument. Text-field focus uses pixels when AXPress is unavailable. The
fixture activates its owned window before pointer input so AppKit consumes
foreground events before temporary activation restoration.

A successful dialog submission can close its addressed window. Roder keeps
the resulting after-action capture error and invalidates grounding; the
fixture independently confirms submission, then observes a remaining window
without retrying input. Native window resize is independently checked within
the driver's documented two-point readback tolerance. Retina and capped
full-desktop cursor coordinates are verified against the OS pointer position;
Cua applies the screenshot transform once.

Use one local Roder process for physical desktop automation. Its process-wide
fence protects its sessions; separate processes and human activity share the
same desktop. macOS background keyboard/drag restrictions are explicit
refusals, not silently escalated inputs. Native Wayland, Intel macOS and other
macOS versions remain separately unqualified.


Final macOS change validation: 18 Cua unit/boundary/local-routing tests passed;
102 config tests passed with 1 ignored; 3,295 remaining-workspace tests passed
serially with 68 ignored and the previously failing unmodified Jev package
excluded. Public JSON-RPC e2e passed 132 tests with 1 ignored when all ambient
API-key/token variables were removed from the child test process. The initial
credential cleanup missed `RODER_CURSOR_API_KEY` and other provider variables,
causing authentication/tool-discovery fixture assertions; the clean rerun
passed. A process-host dispatch timeout and the three existing native Chrome
ACP tests passed isolated retries after initial timing failures. The final full
ACP run passed 15 of 16 tests, including all six Cua checks; the unmodified
`native_computer_partial_failure_returns_screen_and_stops_remaining_actions`
fixture intermittently missed its `filters` event at
`tests/acp_native_computer.rs:294`. The full ACP suite is not a clean pass.
Changed-file formatting, strict Cua Clippy (`--all-targets --no-deps`),
shared/Linux offline fixtures, release metadata, and a real
built CLI `roder acp` initialize smoke passed. The final Calculator app-server
and owned AppKit fixture are stopped; the preexisting Calculator is preserved.
The verified signed Cua app and its granted daemon remain available locally.

## Browser on the full X11 desktop

The [public browser report](../examples/cua-linux/evidence/2026-10-08/browser-model-final/report.json)
passed with Chrome **155.0.8059.39**, Cua **0.34.0**, XFCE/X11 and a live
`gpt-5.4` decision model using only Cua tools through the built Roder app-server.
The run made **33 model requests, 32 with actual image blocks**, and recorded
36 public tool executions. The [current ordered audit](../examples/cua-linux/evidence/2026-10-08/browser-model-final/audit.json)
passes without replaying GUI input.

Native input signed into a loopback-only fixture website. Roder then attached
the exact running Chrome profile, observed semantic snapshots with actual tab
PNGs, navigated, typed `café λ 日本語` plus the unique run marker, and submitted
a form with trusted foreground browser input. Native Ctrl+L, ASCII URL typing
and Enter subsequently revisited the saved receipt. The independent website
oracle verifies authentication, exact submitted text and later receipt reads;
the original trace proves native address-bar input followed by fresh page proof.
Attachment reports no profile copy, new profile, launch or restart. Explicit
session cleanup completed and revoked the attachment.

The first exploratory attempt failed because Chrome did not register its
native ATK bridge. Provisioning now sets `ACCESSIBILITY_ENABLED=1` as well as
`--force-renderer-accessibility`, verifies Chrome's native registration, and
uses the actual desktop session. On the accepted run, automatic driver setup
still hit a setup-page timing refusal. The live model observed that state,
selected Chrome's setup tab and exact checkbox through native Cua input, then
prepared/bound successfully. This qualifies the observable recovery path; it
does not claim single-call automatic setup is reliable on this VNC image.

Chrome uses `--no-sandbox` only in this disposable test container; the production
contributor does not launch it with that flag. The test uses a synthetic local
signed-in session. Real personal account attachment, isolated driver-launched
profiles in this container, other browser products and the local macOS browser
route are not live-qualified by this run. macOS desktop/calculator results above
remain separate. Existing-profile access requires both explicit Roder config
and an independent driver grant; neither is enabled by default.

Current focused checks: **26 Cua tests**, **102 config tests passed / 1 ignored**,
**six existing Cua ACP wire checks**, **18 Linux offline checks**, strict Cua
Clippy, Python compilation, changed-file formatting, changeset/release config
and diff gates. New browser boundary checks cover foreign thread/runner handles,
stale refs after snapshots/native input, Plan refusal, approval classification,
profile grants, cancellation, corrupt captures, refusal with fresh media,
explicit session revocation and bounded inline handles on large pages.

The failed exploratory sandbox and superseded desktop viewer sandbox are
verified TERMINATED. The accepted browser desktop is retained for viewing with
its creation-bounded 3-hour TTL; see the separate retention receipt. The local
preview collector stops cloud reads after one hour and preserves its last frame.
