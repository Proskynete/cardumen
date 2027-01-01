## 1. Memory

- [x] 1.1 Two drawables: `desired_maximum_frame_latency: 1`
- [x] 1.2 `budget.sh`: app memory = footprint − IOSurface dirty (visible and hidden), surfaces printed apart

## 2. Docs and verify

- [x] 2.1 README: what the budget measures; Telegram in the network line
- [x] 2.2 `scripts/budget.sh` passes; by hand: scrolling and resizing stay smooth

> Closed 2026-12-15: `scripts/budget.sh` passes (262 ms, 47.1 MB app, 39.5 MB hidden, 0.28% CPU, 33.7 MB surfaces); the user restarted on two drawables with no stutter reported.
