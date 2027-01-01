#!/usr/bin/env python3
"""Add Cardumen's hooks and status line to Claude Code (~/.claude/settings.json) and, when
Codex is there, its hooks to ~/.codex/hooks.json (idempotent, keeps a backup).

Each hook reports `<pane> <event>` to the Cardumen instance the session runs in. The
status line reports the plan's limits and then runs the one that was there before.
Neither does anything outside Cardumen.
"""
import json
import os
import shutil
import time
from pathlib import Path

MARK = "CARDUMEN_SOCKET"
EVENTS = {
    "SessionStart": "start",
    "UserPromptSubmit": "prompt",
    "PostToolUse": "tool",
    "PermissionRequest": "waiting",
    "Stop": "stop",
    "StopFailure": "stop",
    "SessionEnd": "end",
}
# Codex runs the same hooks, except for a turn that ends in an error.
CODEX_EVENTS = {name: f"codex:{event}" for name, event in EVENTS.items() if name != "StopFailure"}


def command(event: str) -> str:
    # The hook's JSON payload (stdin) follows the event, with newlines removed.
    return (
        f'[ -n "${MARK}" ] && {{ printf \'%s {event} \' "$CARDUMEN_PANE"; tr -d \'\\n\'; echo; }} '
        f'| nc -U -w 1 "${MARK}" >/dev/null 2>&1; exit 0'
    )


# Reads the JSON once. The report goes in the background, with its output closed, so the
# status line never waits for it.
STATUS_LINE = (
    f'J=$(cat); {{ [ -n "${MARK}" ] && {{ printf \'%s limits \' "$CARDUMEN_PANE"; printf \'%s\' "$J" | tr -d \'\\n\'; echo; }} '
    f'| nc -U -w 1 "${MARK}"; }} >/dev/null 2>&1 & printf \'%s\' "$J" | {{ '
)


def install_status_line(settings: dict) -> bool:
    """Wrap `statusLine.command`, keeping its other options; False when already done."""
    line = settings.setdefault("statusLine", {"type": "command"})
    previous = line.get("command") or ":"
    if STATUS_LINE in previous:
        return False
    # The new line keeps the brace out of a comment that ends the previous command.
    line["command"] = f"{STATUS_LINE}{previous}\n}}"
    return True


def install_hooks(hooks: dict, events: dict[str, str]) -> bool:
    """Put our entry in each event, keeping other tools' hooks; False when already done."""
    changed = False
    for name, event in events.items():
        groups = hooks.setdefault(name, [])
        wanted = command(event)
        ours = [g for g in groups if any(MARK in h.get("command", "") for h in g.get("hooks", []))]
        if len(ours) == 1 and ours[0]["hooks"][0].get("command") == wanted:
            continue
        # Replace older Cardumen entries; other tools' hooks stay untouched.
        groups[:] = [g for g in groups if g not in ours]
        groups.append({"hooks": [{"type": "command", "command": wanted}]})
        changed = True
    return changed


def update(path: Path, install) -> bool:
    """Apply `install` to a JSON file, with a backup; False when it changed nothing."""
    settings = json.loads(path.read_text()) if path.exists() else {}
    if not install(settings):
        print(f"hooks already installed in {path}")
        return False
    if path.exists():
        backup = path.with_name(f"{path.name}.bak-{time.strftime('%Y%m%d-%H%M%S')}")
        shutil.copy2(path, backup)
        print(f"backup: {backup}")
    path.write_text(json.dumps(settings, indent=2) + "\n")
    print(f"hooks installed in {path}")
    return True


def claude(settings: dict) -> bool:
    status_line = install_status_line(settings)
    return install_hooks(settings.setdefault("hooks", {}), EVENTS) or status_line


def codex(settings: dict) -> bool:
    return install_hooks(settings.setdefault("hooks", {}), CODEX_EVENTS)


def main() -> None:
    # Each agent makes its folder on its first run: without it, it is not used here.
    claude_home = Path.home() / ".claude"
    codex_home = Path(os.environ.get("CODEX_HOME") or Path.home() / ".codex")
    if claude_home.is_dir():
        update(claude_home / "settings.json", claude)
    if codex_home.is_dir() and update(codex_home / "hooks.json", codex):
        print("Codex: open it once and approve the hooks when it asks")
    if not claude_home.is_dir() and not codex_home.is_dir():
        print("neither Claude Code nor Codex found: open one of them once, then run this again")


if __name__ == "__main__":
    main()
