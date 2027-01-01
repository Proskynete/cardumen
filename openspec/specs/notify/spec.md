# notify Specification

## Purpose
Tell the user on their phone, through a Telegram bot they configure, that a Claude Code session is waiting for them, so sessions do not sit idle while they are away from the Mac, and that a plan limit is near.
## Requirements
### Requirement: Configuration
Pushes SHALL be off unless both `telegram_token` (a bot token, `<digits>:<letters, digits, _ or ->`) and `telegram_chat` (a numeric chat id, optionally negative) are set in `[notify]` of `~/.config/cardumen/config.toml`. A value that does not match its format SHALL turn pushes off. `after` SHALL set the seconds a session must keep waiting before a push (default 60, minimum 0). `done` SHALL also enable a push when a turn ends (default false).

#### Scenario: Configured
- **WHEN** `[notify]` has `telegram_token = "123456:ABC-def_1"` and `telegram_chat = "987654321"`
- **THEN** pushes go to that Telegram chat

#### Scenario: Not configured
- **WHEN** the config has no `[notify]` section, or only one of the two values, and a session starts waiting
- **THEN** no network request is made

### Requirement: Push when a session waits
When a pane's Claude session changes to waiting, the system SHALL wait `after` seconds. If the same pane is still in that same waiting state and the user is away (the Cardumen window is not focused, or no key, mouse or trackpad input reached macOS during the whole delay), the system SHALL send one Telegram `sendMessage` with the title "Cardumen · <tab name>", the line "Te espera: <tool>", and a short description: for AskUserQuestion, the question and its option labels; otherwise the `description` Claude Code gives for the tool call when there is one, else the name of the file it touches. The command and other arguments SHALL never be sent. A waiting push SHALL carry the buttons "✅ Aprobar" and "❌ Rechazar". The bot token SHALL NOT appear in any process's command-line arguments. With `done` enabled, a turn that ends while the window is not focused SHALL push "Lista" after the same delay if the pane is still done, followed by Claude's last message of that turn (its text, not tool calls), cut at 3500 characters so the push fits Telegram's limit. A session SHALL get at most one push per waiting or done state. Pushes SHALL go as Telegram HTML: the title in bold, the closing hint in italics, and Claude's Markdown mapped to the tags Telegram renders (fenced code to <pre>, `code` to <code>, **bold** and headings to <b>, list dashes to •) with <, > and & escaped; a marker without its pair SHALL stay as typed. If Telegram rejects the HTML, the same push SHALL be sent again as plain text. The request SHALL run off the UI thread with a 10-second timeout, and failures SHALL be ignored.

The delay SHALL run even while macOS would put a background Cardumen to sleep: the bundle SHALL opt out of App Nap.

#### Scenario: Away from the Mac
- **WHEN** the bot is configured, `after = 60`, and session "api" asks permission for Bash with the description "Corre los tests" and the command `TOKEN=abc npm test`, while Cardumen is in the background
- **THEN** after 60 seconds the phone gets "Cardumen · api" / "Te espera: Bash" / "Corre los tests" with the two buttons, and nothing from the command

#### Scenario: A question from Claude
- **WHEN** session "api" asks with AskUserQuestion "¿Cuál Chrome?" with options "Browser 1" and "Otro"
- **THEN** the push reads "Te espera: AskUserQuestion" / "¿Cuál Chrome?" / "Opciones: Browser 1 · Otro"

#### Scenario: Turn ends with a question
- **WHEN** `done = true` and the turn in "api" ends with the message "Terminé. ¿Apruebas el diseño así?" while the user is away
- **THEN** the push reads "Lista" followed by "Terminé. ¿Apruebas el diseño así?"

#### Scenario: Markdown in the message
- **WHEN** the turn ends with "Listo. Corre `cargo test` y mira **src/main.rs** (a < b)."
- **THEN** the phone shows "cargo test" as code, "src/main.rs" in bold and "a < b" as typed

#### Scenario: Answered in time
- **WHEN** the user approves the request 20 seconds after it appeared
- **THEN** no push is sent

#### Scenario: At the Mac
- **WHEN** the Cardumen window is focused and the user typed or moved the mouse during the delay
- **THEN** no push is sent

#### Scenario: Window left open
- **WHEN** the Cardumen window is focused but nothing was typed, clicked or moved for the whole delay
- **THEN** the push is sent as if the window were in the background

### Requirement: Push when a limit is near
When a report takes a window of an agent's plan to 80% or more and the user is away (the Cardumen window is not focused, or no key, mouse or trackpad input reached macOS for `after` seconds), the system SHALL send one push with the title "Cardumen · <agent>" and the line "Límite <window>: <percentage> · hasta <reset>". A window SHALL be pushed at most once until it resets, also across a relaunch. This push SHALL have no buttons and SHALL NOT start reading replies. A reply to it SHALL type and approve nothing, and the chat SHALL show "Ese aviso no es de una sesión".

#### Scenario: Away at 80%
- **WHEN** the bot is configured, Cardumen is in the background and a session reports the 5-hour window at 80%, resetting today at 17:50
- **THEN** the phone gets "Cardumen · Claude" / "Límite 5 h: 80% · hasta 17:50", and nothing more when it reaches 90%

#### Scenario: At the Mac when it happens
- **WHEN** the window is focused and the user is typing when it reaches 80%
- **THEN** no push is sent; the sidebar shows it

#### Scenario: Ok to the alert
- **WHEN** a session waits for a permission and the user replies "ok" to a limit push
- **THEN** the request is not approved

### Requirement: Reply from Telegram
For 30 minutes after each push, the system SHALL read the bot's updates (Telegram `getUpdates`, long polling) and act on those that come from the configured chat and were sent after the polling started. Updates from any other chat SHALL be ignored. Outside that window no request SHALL be made.
- "✅ Aprobar" SHALL choose the first option of Claude Code's permission prompt in that pane, and "❌ Rechazar" SHALL press Esc. Both SHALL act only while the pane is still in the same waiting state the push was sent for. Otherwise the button SHALL answer "Ya no está esperando" and do nothing.
- A text message SHALL go to the pane of the push it replies to, or of the last push when it replies to none. While that pane is waiting, the short answers "ok", "okay", "sí", "si", "yes", "dale" and "👍" (case and trailing punctuation ignored) SHALL act as "✅ Aprobar", and "no" and "👎" as "❌ Rechazar", with the same rules as the buttons. Any other text SHALL reject the request (Esc) and then be typed as Claude's instruction. When the pane is not waiting, the text SHALL be typed as a new prompt.
- When a reply arrives for a pane that is waiting on a request other than the one of the push answered (a newer request the user has not seen), the system SHALL type nothing. It SHALL send the push for the current request at once, with its buttons, regardless of the delay and of the window focus.
- After any reply from the chat, and for 30 minutes, pushes SHALL go out as soon as a session waits (no `after` delay), still only while the window is not focused. The text SHALL be pasted (bracketed when the program asks for it) and followed by Enter.
- Every action SHALL be confirmed in the chat ("Aprobado", "Rechazado", "Enviado a <tab name>"), and the buttons of a used push SHALL be removed.
- Texts starting with "/" SHALL be ignored. The bot token and the texts SHALL NOT be written to logs.

#### Scenario: Approve from the phone
- **WHEN** the push for "api" waiting on Bash arrives and the user taps "✅ Aprobar" while "api" is still waiting
- **THEN** Claude Code in "api" runs the command, and the chat shows "Aprobado"

#### Scenario: Answer with text
- **WHEN** the user replies "usa pnpm en vez de npm" to that push
- **THEN** the request is rejected, "usa pnpm en vez de npm" is sent to Claude in "api", and the chat shows "Enviado a api"

#### Scenario: Short answer
- **WHEN** the user replies "Sí." to the push while "api" is still waiting on it
- **THEN** the request is approved, as with "✅ Aprobar"

#### Scenario: Answer to an older push
- **WHEN** "api" now waits on a second request that was not pushed yet, and the user writes "yes" in the chat
- **THEN** nothing is typed, and the push for the second request arrives at once with its buttons

#### Scenario: Conversation from the phone
- **WHEN** the user answered from Telegram 5 minutes ago and Cardumen is in the background when "api" asks permission again
- **THEN** the push arrives right away instead of after `after` seconds

#### Scenario: Stale button
- **WHEN** the user already approved on the Mac and then taps "✅ Aprobar"
- **THEN** nothing is typed and the chat shows "Ya no está esperando"

#### Scenario: Someone else writes to the bot
- **WHEN** a message reaches the bot from a chat other than `telegram_chat`
- **THEN** it is ignored

