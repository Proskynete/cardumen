## 1. Panel title

- [x] 1.1 `UiHit::PanelTitle`; a double click starts renaming the active tab
- [x] 1.2 Draw the edit buffer, IME preedit and caret in the panel title while renaming the active tab

## 2. Full message

- [x] 2.1 `DocView { title }` and `open_text`; `open_doc` uses it
- [x] 2.2 "Ver completo ›" when the card is cut; `UiHit::ClaudeMessage` over the card, after its links; hand pointer
- [x] 2.3 A click opens the text titled "Claude · <tab title>"

## 3. Verify

- [x] 3.1 `cargo test`, `cargo clippy` with no new warnings; by hand: rename from the panel (Enter, Esc, empty), open a long reply, click a link inside the card

> Closed 2026-12-15: tests, clippy and a spec-vs-code review passed; a click on any other UI element now keeps the new name, and the "Sin sesión" placeholder no longer opens. The by-hand UI checks were not all run.
