# Targeted diagnostics

merged_checks uses the app's headless constructor and real settings/model/UI
library. The development run used production sources with unrelated transport
and native-call leaves stubbed. Running this example from the full source tree
requires the full app dependencies; the example is not proof of native Mac runtime.

`chip_scroll_checks` now checks wrapped controls within220px; the previous horizontal-scroll behavior is superseded.

`search_state_checks` uses real App event handling to check stale query/chat errors are ignored, a current failure ends the pending state, and a successful response clears the error. Separate native GUI fixtures verify HTTP503-to-success rendering. These are targeted diagnostics, not the full GUI suite.

`refusal_state_checks` verifies real App handling restores unsupported image pixels, caption and quote. It uses no live transport and does not claim UI pixel or native Mac validation. Some diagnostics start optional background helpers that are terminated on exit.

`late_send_checks` uses real App event handling to check late Beeper text/caption failures retain copyable content when a newer current or parked draft exists, without overwriting it. Empty composers still restore normally. Retention uses the existing dismissible error list, not a durable recovery archive; errors can be evicted by later errors. This check is not UI pixel or native Mac validation.

`repair_checks` checks network slots1/10, unchanged plain digits, exact pinned/list modifier separation, missing-slot no-op and unreplied toggling using real App/UI code. Mac hardware keyboard remains user-trial work.
