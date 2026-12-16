## Why

`scripts/budget.sh` failed at ~95 MB against its 60 MB limit on a Retina MacBook, for today's code and for the code that passed when the budget was set (Nov 30: 98.2 MB vs 97.8 MB today, same breakdown). Half of the footprint is the window's drawables (IOSurface): about 17 MB each for the 1320×820 test window at 2x, and the app kept three. They scale with the display's pixel density, which the app does not control. The other ~47 MB (fonts, terminal grids, threads) is what the code decides and what the README's "~45 MB" refers to.

## What Changes

- The window keeps two drawables instead of three (`desired_maximum_frame_latency: 1`): −17 MB on Retina. A terminal frame takes far less than one refresh, so no frames are lost in practice.
- `scripts/budget.sh` checks **app memory** (physical footprint minus the window's IOSurface memory) against 60 MB, visible and hidden, and prints the window surfaces separately without a limit.
- README: the budget line says what is measured, and the network line mentions the optional Telegram pushes.

## Capabilities

### New Capabilities

### Modified Capabilities
- `perf-budget`: memory is measured without the window surfaces, which are reported apart.

## Impact

`src/renderer/mod.rs` (one value), `scripts/budget.sh`, `README.md`.
