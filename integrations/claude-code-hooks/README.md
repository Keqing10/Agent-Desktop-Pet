# Claude Code Hooks Integration

Merge the following snippet into `~/.claude/settings.json` to push Claude Code
lifecycle events to the **Claude 大小姐** pet on `http://127.0.0.1:17420/event`:

```json
{
  "hooks": {
    "PreToolUse": [
      {
        "matcher": "*",
        "hooks": [
          {
            "type": "command",
            "command": "curl -sS -m 0.2 -X POST http://127.0.0.1:17420/event -H \"Content-Type: application/json\" -d \"{\\\"source\\\":\\\"claude_code\\\",\\\"event\\\":\\\"tool_start\\\"}\" > NUL 2>&1 || exit 0"
          }
        ]
      }
    ],
    "Stop": [
      {
        "hooks": [
          {
            "type": "command",
            "command": "curl -sS -m 0.2 -X POST http://127.0.0.1:17420/event -H \"Content-Type: application/json\" -d \"{\\\"source\\\":\\\"claude_code\\\",\\\"event\\\":\\\"done\\\"}\" > NUL 2>&1 || exit 0"
          }
        ]
      }
    ]
  }
}
```
