## ADDED Requirements

### Requirement: Context and tokens of the session
For a pane with a Claude Code session, the system SHALL compute the context in use as the input, cache-read and cache-creation tokens of the last assistant reply in its transcript. It SHALL also compute the tokens generated as the sum of output tokens over every reply of that transcript, each reply counted once. The panel SHALL show "Contexto <k> de <window> · <pct>% · <k> generados" under the model, with a thin bar that is warm at 80% or more. The sidebar row SHALL append "· <pct>%" to its status line. The window SHALL be `context_window` from the config when set, else 200,000 tokens, else 1,000,000 when the context in use exceeds 200,000. Values SHALL update whenever the transcript is read after a hook. Reading SHALL be incremental: only bytes added since the last read are parsed for the sum.

#### Scenario: Mid session
- **WHEN** the last reply used 100,000 input-side tokens and the session generated 48,000 output tokens
- **THEN** the panel shows "Contexto 100k de 200k · 50% · 48k generados" and the sidebar shows "· 50%"

#### Scenario: Near the limit
- **WHEN** the context in use is 170,000 of 200,000
- **THEN** the bar is drawn in the warm colour

#### Scenario: Large context
- **WHEN** the context in use is 350,000 and no `context_window` is set
- **THEN** the panel shows "Contexto 350k de 1M · 35%"

#### Scenario: No Claude
- **WHEN** the pane has no Claude session
- **THEN** no context line or percentage is shown
