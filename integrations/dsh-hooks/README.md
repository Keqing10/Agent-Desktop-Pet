# DeepSeek Harness (DSH) Hooks Integration

When no hook event is configured, `agent-desktop-pet` uses a lightweight
fallback that checks top-level session folder `mtime`s under `~/.dsh/sessions/`
without decompressing `.zstd` logs.

For instant, fine-grained pose updates (thinking / reading / writing /
searching / waiting / error), add a `dsh-hooks` patch in your DSH profile
(`cordis.patch.yml`) forwarding events to `http://127.0.0.1:17420/event`:

```yaml
- id: dsh-hooks-pet
  name: dsh-hooks
  config:
    hooks:
      - on: 'turn/start'
        run: 'curl -sS -m 0.2 -X POST http://127.0.0.1:17420/event -H "Content-Type: application/json" -d "{\"source\":\"dsh\",\"event\":\"thinking\"}" > NUL 2>&1 || exit 0'
      - on: 'approval/asked'
        run: 'curl -sS -m 0.2 -X POST http://127.0.0.1:17420/event -H "Content-Type: application/json" -d "{\"source\":\"dsh\",\"event\":\"waiting\"}" > NUL 2>&1 || exit 0'
      - on: 'turn/end'
        when: 'completed'
        run: 'curl -sS -m 0.2 -X POST http://127.0.0.1:17420/event -H "Content-Type: application/json" -d "{\"source\":\"dsh\",\"event\":\"done\"}" > NUL 2>&1 || exit 0'
```
