## Context

`vmmap --summary` splits the footprint by region. On this Mac (built-in Retina display, macOS 27.2) the budget session showed 97.8 MB: IOSurface 50.6 MB (3 drawables of ~17 MB), Malloc Small 17 MB, stacks 6.5 MB, GPU driver memory ~10 MB, the rest under 2 MB each. The Nov 30 build measured the same, so the overrun comes from the display, not from the code.

## Goals / Non-Goals

**Goals:** a budget whose result depends on the code, not on the screen it runs on; cut what is cheap to cut.

**Non-Goals:** shrinking fonts or grids now (no cheap win found), changing the limits.

## Decisions

- **Subtract IOSurface dirty memory.** It is the drawables of the window (and nothing else in Cardumen uses IOSurfaces). Its size is width × height × 4 bytes × drawables, all set by the window and the display. Alternatives: raise the limit to ~90 MB (it would pass or fail depending on the display), or force a 1x window (not possible from outside).
- **Report the surfaces anyway**, so a change that adds drawables is still visible.
- **Two drawables.** `desired_maximum_frame_latency: 1` makes wgpu set `maximumDrawableCount` to 2. With `Fifo`, a frame that misses a refresh waits for the next one; Cardumen draws well under 16 ms, so it should not happen.

## Risks / Trade-offs

- [Scrolling or resizing could stutter if a frame ever takes longer than a refresh] → measured first frames ~270 ms and idle CPU 0.3% are unchanged; to be watched by hand.
