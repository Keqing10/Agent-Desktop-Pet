// Fail-open hook bridge: forwards Antigravity lifecycle events to agent-desktop-pet.
// Never logs prompts, never blocks Antigravity, always exits 0 with `{}`.
import http from 'node:http';

const PORT = Number(process.env.PET_HOOK_PORT || 17420);

function readStdin() {
  return new Promise((resolve) => {
    let data = '';
    process.stdin.setEncoding('utf8');
    process.stdin.on('data', (chunk) => { data += chunk; });
    process.stdin.on('end', () => resolve(data));
    process.stdin.on('error', () => resolve(''));
    setTimeout(() => resolve(data), 150).unref();
  });
}

function mapPayload(input) {
  const hook = String(input.hookEventName || '');
  const model = typeof input.modelName === 'string' ? input.modelName : undefined;
  const base = { source: 'antigravity', model };

  switch (hook) {
    case 'SessionStart':
      return { ...base, event: 'session_start' };
    case 'PreInvocation':
      return { ...base, event: 'thinking' };
    case 'PreToolUse': {
      let tool = input.toolCall && typeof input.toolCall.name === 'string'
        ? input.toolCall.name
        : undefined;
      if (tool) {
        const lower = tool.trim().toLowerCase();
        if ((lower === 'call_mcp_tool' || lower === 'mcp_tool' || lower === 'mcp')
            && input.toolCall && input.toolCall.args && typeof input.toolCall.args === 'object') {
          const args = input.toolCall.args;
          const inner = args.ToolName || args.toolName || args.name;
          if (typeof inner === 'string' && inner.trim()) {
            tool = inner.trim();
          }
        }
      }
      return { ...base, event: 'tool_start', tool };
    }
    case 'PostToolUse':
      if (input.error) {
        return { ...base, event: 'error', detail: 'Antigravity 工具调用失败' };
      }
      return { ...base, event: 'tool_end' };
    case 'Stop':
      if (input.terminationReason === 'ERROR') {
        return { ...base, event: 'error', detail: 'Antigravity 执行出错' };
      }
      if (input.terminationReason === 'USER_CANCELED') {
        return { ...base, event: 'idle' };
      }
      if (input.terminationReason === 'TERMINAL_STEP_TYPE' || input.fullyIdle === false) {
        return null;
      }
      return { ...base, event: 'done' };
    default:
      return null;
  }
}

function postEvent(payload) {
  return new Promise((resolve) => {
    const body = Buffer.from(JSON.stringify(payload), 'utf8');
    const req = http.request(
      {
        host: '127.0.0.1',
        port: PORT,
        path: '/event',
        method: 'POST',
        headers: {
          'Content-Type': 'application/json',
          'Content-Length': body.length,
        },
        timeout: 150,
      },
      (res) => {
        res.resume();
        res.on('end', resolve);
      },
    );
    req.on('error', resolve);
    req.on('timeout', () => { req.destroy(); resolve(); });
    req.write(body);
    req.end();
  });
}

try {
  const raw = await readStdin();
  if (raw.trim()) {
    const input = JSON.parse(raw);
    const payload = mapPayload(input);
    if (payload) {
      await postEvent(payload);
    }
  }
} catch {
  // Fail open silently.
}

process.stdout.write('{}\n');
process.exit(0);
