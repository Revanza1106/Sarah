# CMS AI

AI integration for the CMS. Spec in [`agent.md`](./agent.md).

## Repo contents

| Directory | Description |
| --- | --- |
| [`ai-service/`](./ai-service/README.md) | The AI service (Rust + Docker). Setup and API contract are in its README |
| `scripts/` | Test helpers for the LLM proxy |
| `connectors/` | Lives inside `ai-service`, YAML-based tool definitions |

## Quick start

```bash
cp ai-service/.env.example ai-service/.env   # then fill in OLLAMA_API_KEY and JWT_SECRET
docker compose up -d --build ai-service
curl http://localhost:8086/ai/health
```

## Helper scripts

| Command | Purpose |
| --- | --- |
| `./scripts/llm-check.sh` | Integration test against the LLM proxy, per `agent.md` section 15 |
| `./scripts/llm.py ask "..."` | Streaming chat straight to the LLM |
| `./scripts/llm.py raw "..."` | Dump the raw NDJSON, line by line |
| `./scripts/llm.py loop "..."` | Minimal agent loop with a dummy tool |
| `./scripts/mint-token.py u-1 list_devices` | Mint a chat token for testing |
| `./scripts/chat.sh "..."` | Chat client that tracks the session for you (see below) |

## Starting a chat session

`conversation_id` is returned as the first SSE event (`event: session`) and must be sent back on the next message to continue the conversation. `scripts/chat.sh` handles this automatically:

```bash
./scripts/chat.sh -n "first message"      # -n starts a new session
./scripts/chat.sh "the follow-up"         # reuses the last session automatically
USER_ID=u-9 TOOLS="list_devices" ./scripts/chat.sh "Which TV is offline?"
```

With plain curl, carry `conversation_id` yourself:

```bash
TOKEN=$(./scripts/mint-token.py u-123 list_devices)

curl -N -X POST http://localhost:8086/ai/chat \
  -H "Authorization: Bearer $TOKEN" -H 'Content-Type: application/json' \
  -d '{"message":"hi"}'
# -> event: session \n data: {"conversation_id":"abc-123"}

curl -N -X POST http://localhost:8086/ai/chat \
  -H "Authorization: Bearer $TOKEN" -H 'Content-Type: application/json' \
  -d '{"message":"continuing...","conversation_id":"abc-123"}'
```

## Environment notes

Model allowlist. The gateway only allows `qwen3.8:27b`, even though `/api/tags`
lists 12 models. Any other model gets
`403 {"detail":"Model '...' tidak diizinkan."}`.

The `/llm` prefix is required. Without it, the request hits a different web
app and comes back as a 404 HTML page, not JSON.

TLS. Stock macOS Python uses LibreSSL 2.8.3 without TLS 1.3 and fails the
handshake to the gateway. `scripts/llm.py` automatically switches to a Python
build with modern OpenSSL. The Rust service uses rustls, so it isn't affected.

LLM capacity. Measured at 124 tokens/sec, but only 2 parallel generations for
the whole organization. That number caps the capacity of the entire system.
