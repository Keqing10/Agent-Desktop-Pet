# Codex Hooks Integration (Optional)

By default, `agent-desktop-pet` already tracks Codex automatically via zero-scan
WAL stat-gating on `~/.codex/state_5.sqlite` + incremental byte-offset tailing
on the active rollout `.jsonl` file.

If you prefer instant push events via Codex's `~/.codex/hooks.json`, configure
a command hook that sends a POST directly to `http://127.0.0.1:17420/event`:

```json
{
  "source": "codex",
  "event": "tool_start",
  "tool": "edit_file",
  "thread_id": "<optional-thread-id>"
}
```
