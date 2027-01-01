## MODIFIED Requirements

### Requirement: Context and tokens of the session
For a pane with a Claude Code session, the system SHALL compute the context in use as the input, cache-read and cache-creation tokens of the last assistant reply in its transcript. It SHALL also compute the tokens generated as the sum of output tokens over every reply of that transcript, each reply counted once. The panel SHALL show "Contexto <k> de <window> · <pct>% · <k> generados" under the model, with a thin bar that is warm at 80% or more. The sidebar row SHALL append "· <pct>%" to its status line. The window SHALL be `context_window` from the config when set. Otherwise it SHALL be the size reported by Claude Code's hooks or, without it, 200,000 tokens, or 1,000,000 when the context in use exceeds 200,000; and when that size is above 400,000 and the context in use is not, it SHALL be 400,000, near which Claude Code compacts by default. A size reported from inside a subagent SHALL be ignored, since it is the one of its own model. When the session ends, its context and tokens SHALL be dropped. Values SHALL update whenever the transcript is read after a hook. Reading SHALL be incremental: only bytes added since the last read are parsed for the sum.

#### Scenario: Mid session
- **WHEN** the hooks report a window of 200,000, the last reply used 100,000 input-side tokens and the session generated 48,000 output tokens
- **THEN** the panel shows "Contexto 100k de 200k · 50% · 48k generados" and the sidebar shows "· 50%"

#### Scenario: Model with a 1M window
- **WHEN** the hooks report a window of 1,000,000 and the context in use is 180,000
- **THEN** the panel shows "Contexto 180k de 400k · 45%"

#### Scenario: Near the limit
- **WHEN** the context in use is 340,000 of 400,000
- **THEN** the bar is drawn in the warm colour

#### Scenario: Large context
- **WHEN** the hooks report a window of 1,000,000 and the context in use is 520,000
- **THEN** the panel shows "Contexto 520k de 1M · 52%"

#### Scenario: Configured window
- **WHEN** `context_window = 1000000` and the context in use is 350,000
- **THEN** the panel shows "Contexto 350k de 1M · 35%"

#### Scenario: Subagent with a smaller model
- **WHEN** the session's window is 1,000,000 and a subagent's hook reports 200,000
- **THEN** the context is still measured against 400,000

#### Scenario: New conversation
- **WHEN** the session is at 85% and the user runs `/clear`
- **THEN** no percentage or warning is shown until the first reply of the new one

#### Scenario: No Claude
- **WHEN** the pane has no Claude session
- **THEN** no context line or percentage is shown

## ADDED Requirements

### Requirement: Warn before compaction
When the context in use of a session is at 80% or more of its window, the sidebar SHALL show its percentage in the warm colour, whatever the colour of the state, and the panel SHALL show "Cerca de compactarse" under the bar. While that session is done, the panel SHALL also show "Compactar ahora ›"; a click SHALL type `/compact` and Enter in its pane. The system SHALL NOT compact without a click.

#### Scenario: Warning in the sidebar
- **WHEN** a session in another tab goes from 78% to 81%
- **THEN** its row shows "81%" in warm

#### Scenario: Compact now
- **WHEN** the session is done at 85% and the user clicks "Compactar ahora ›"
- **THEN** Claude Code runs `/compact` in that pane

#### Scenario: Still working
- **WHEN** the session is working or waiting at 85%
- **THEN** the panel shows "Cerca de compactarse" without "Compactar ahora ›"

#### Scenario: After compacting
- **WHEN** the context drops to 12% with the next reply
- **THEN** the warning is gone
