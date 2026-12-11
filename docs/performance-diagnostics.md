# Performance diagnostics

Set `SOLMU_PERF=1` (any value other than empty or `0`) when starting Solmu to
see where time goes. Every ten seconds a short summary is written to standard
error:

```
solmu-perf frames=412 slow=9 max=71ms mean=3ms
solmu-perf events_applied=380 batches=36 max=22ms mean=1ms
solmu-perf worker SendText n=2 slow=0 max=140ms mean=96ms
solmu-perf worker poll:messages n=3 slow=1 max=612ms mean=240ms
solmu-perf worker-wait LoadChat n=4 slow=2 max=1830ms mean=520ms
```

- `frames`: UI frames drawn, how many took longer than 16 ms (`slow`), and the
  slowest and mean frame.
- `events_applied` and `batches`: backend events applied on the UI thread and
  the passes that applied them, with the slowest pass.
- `worker`: time the Beeper worker spent in each kind of command, and in its
  timer-driven reads (`poll:messages`, `poll:inventory`, `poll:receipts`).
- `worker-wait`: for each kind of command, how long it waited between the UI
  sending it and the worker taking it up. A long wait beside a short `worker`
  time means the command sat behind other work, for example opening a chat
  (`LoadChat`) while a slow read ran.

The counters are off by default, cost nothing when off, and nothing leaves the
machine. Only counts, command variant names and durations are recorded, never
message text, chat names, contact details or payloads.
