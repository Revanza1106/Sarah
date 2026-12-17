# CMS AI Service

Standalone AI service for the Laravel CMS. Written in Rust, run via Docker.

The full design and the reasoning behind each decision live in the
architecture document. The LLM integration spec is in `../agent.md`.

## Status

Working and tested:

- LLM client to the Ollama proxy: NDJSON, bounded retry, redirects disabled
- Agent execution loop with an iteration cap
- Tool registry from YAML, argument validation, execution against Laravel
- Admission control and queuing
- SSE streaming to the frontend
- Chat token verification and per-user tool filtering
- Session continuity: a `conversation_id` is returned on the first event and
  can be sent back to continue the conversation

Not yet built, left for you to continue:

- Endpoints for conversation history and stream cancellation
- Durable history storage (currently in-memory only)
- The tool endpoints on the Laravel side
- The confirmation flow for sensitive operations

## Setup

Three steps.

```bash
# 1. Prepare the config
cp ai-service/.env.example ai-service/.env

# 2. Fill in three values in ai-service/.env
#    OLLAMA_API_KEY        token from the AI team
#    JWT_SECRET             must match exactly what Laravel uses
#    LARAVEL_SERVICE_TOKEN  a long random token, matched on the Laravel side

# 3. Run it
docker compose up -d --build ai-service
```

The service comes up on `http://localhost:8086`.

```bash
curl http://localhost:8086/ai/health
```

If your machine uses a non-default Docker context, name it explicitly:
`docker --context kiri compose up -d ai-service`.

## Day-to-day commands

| Command | Purpose |
| --- | --- |
| `docker compose up -d --build ai-service` | Build and run |
| `docker compose logs -f ai-service` | Follow the logs |
| `docker compose restart ai-service` | Reload after changing `.env` |
| `docker compose down` | Stop |
| `cargo test` | Run unit tests (needs Rust locally) |

Editing files under `connectors/` needs no rebuild, just a `restart`: that
directory is mounted as a volume.

## Code map

```text
src/
  main.rs              bootstrap and graceful shutdown
  config.rs            env vars, fails fast on startup
  error.rs             error-to-HTTP mapping and safe user messages
  queue.rs             LLM slot semaphore, per-user stream cap
  store.rs             conversation history (in-memory for now)
  llm/
    client.rs          POST /api/chat, retry, error classification
    ndjson.rs          line framing, done/error detection
    types.rs           Ollama request and response shapes
  agent/
    executor.rs        the agent execution loop
    history.rs         trimming history against the context window
  tools/
    registry.rs        loads the YAML connectors
    validate.rs        validates arguments coming from the LLM
    laravel.rs         HTTP calls to Laravel's internal endpoints
  http/
    routes.rs          /ai/chat and /ai/health
    auth.rs            chat token verification
    sse.rs             converts agent events to SSE
```

The design doc calls the agent loop module `loop.rs`, but `loop` is a Rust
keyword, so it's named `executor.rs` instead.

## Adding a new tool

Two places, no Rust code to touch.

First, register it in `connectors/cms.yaml`:

```yaml
      - name: list_campaigns
        description: List currently running campaigns.
        endpoint: /list_campaigns
        method: POST
        parameters:
          type: object
          properties:
            status:
              type: string
              enum: [draft, active, done]
```

Second, provide the endpoint on the Laravel side at
`POST /internal/ai/tools/list_campaigns`.

Then `docker compose restart ai-service`.

The `confirm: true` field marks a sensitive operation. The service logs it,
and Laravel must hold off execution until the user confirms.

Validation enforced automatically from the schema: type, `enum`, `pattern`
for ID formats, `maxLength`, `minLength`, `minimum`, `maximum`, and required
properties. Properties not listed in the schema are rejected, not ignored.

## What Laravel needs to provide

### Tool endpoint

```http
POST /internal/ai/tools/{tool_name}
```

Headers the service sends:

| Header | Content |
| --- | --- |
| `X-Service-Token` | matches `LARAVEL_SERVICE_TOKEN` |
| `X-CMS-User-Id` | the CMS user ID that owns the conversation |
| `X-Request-Id` | a UUID for log correlation |

The body is the tool's arguments as-is, already validated. Reply with any
JSON; its content is passed back to the LLM as the tool result. Reply `403`
when the user isn't authorized, and the service will translate that into a
safe message.

Restrict this route to the internal network, and reject requests missing
either header above.

### Chat token

Laravel issues an HS256 JWT when the user opens the chat page:

```json
{
  "sub": "cms-user-id",
  "exp": 1766000000,
  "tools": ["list_devices", "get_device"]
}
```

`tools` is the list of tools that user is allowed to use. Tools outside that
list are never offered to the LLM. Keep the lifetime short, around 5 minutes,
signed with the same `JWT_SECRET`.

The actual authorization decision still happens in Laravel when the tool
runs. The list in the token is only a first-pass filter.

## Contract for the frontend

```http
POST /ai/chat
Authorization: Bearer <chat token>
Content-Type: application/json

{ "message": "Which TV is offline?", "conversation_id": "optional" }
```

The response is `text/event-stream` with the following events:

| Event | Data | Meaning |
| --- | --- | --- |
| `session` | `{"conversation_id":"..."}` | Sent first; save this ID to continue the conversation |
| `queued` | `{"position":2}` | Waiting its turn, show this to the user |
| `delta` | `{"text":"..."}` | A chunk of the answer, append in order |
| `tool_start` | `{"name":"...","status":"mulai"}` | Fetching data |
| `tool_end` | `{"name":"...","status":"selesai"}` | Finished or failed |
| `done` | `{"reason":"stop"}` | The answer is complete |
| `error` | `{"code":"...","message":"..."}` | Failed, a safe message is shown |

Without `done`, the answer is considered incomplete and must not be saved as
the final answer.

Use `fetch` + a `ReadableStream` reader on the frontend, not `EventSource`:
`EventSource` can't send an `Authorization` header or issue a `POST`.

## Testing

```bash
# Test token (in production, Laravel issues this)
TOKEN=$(../scripts/mint-token.py u-123 list_devices)

curl -N -X POST http://localhost:8086/ai/chat \
  -H "Authorization: Bearer $TOKEN" \
  -H 'Content-Type: application/json' \
  -d '{"message":"Which TV is currently offline?"}'
```

Or use `../scripts/chat.sh`, which tracks `conversation_id` across calls for
you:

```bash
../scripts/chat.sh -n "first message"
../scripts/chat.sh "the follow-up"
```

`cargo test` runs 12 unit tests: argument validation, history trimming, tool
result truncation, and queue limits.

### Browser test page (voice + chat)

`static/index.html` is a bare-bones page for other testers to try the chatbot
with voice, served by the Rust binary itself at `/` when
`DEV_TOOLS_ENABLED=true` (already set in `docker-compose.yml`). It mints its
own token via `POST /ai/dev-token` on load, so there's nothing to configure.

- **Wake word:** say "**Halo Sarah**", then your command, either in one
  breath ("Halo Sarah, which TV is offline?") or as two separate utterances —
  the page waits up to 8 seconds for the command after the wake word alone.
- **Text input** is always available as a fallback, including on browsers
  without speech support.
- The mic is paused automatically while the bot is speaking (TTS), so it
  doesn't hear itself and re-trigger the wake word.
- Recognition restarts itself if Chrome stops it after a silence — this is
  normal Web Speech API behavior, not a bug.

Requirements: Chrome or Edge (Web Speech API isn't well supported elsewhere),
and a secure context. `http://localhost:8086` qualifies as-is; if a tester
opens this from another machine over plain `http://`, the browser blocks mic
access silently. Use a tunnel (`cloudflared`, `ngrok`) for that case.

`DEV_TOOLS_ENABLED` must be turned off (remove it from `docker-compose.yml`)
before this is exposed anywhere beyond your own machine: anyone who can reach
`/ai/dev-token` gets a valid chat token for every registered tool.

## Notes

Capacity limit. The LLM infrastructure serves only 2 parallel generations for
the whole organization. `MAX_CONCURRENT_LLM` is set to 2 and should only be
raised after the AI team raises `OLLAMA_NUM_PARALLEL`.

TLS. The binary uses rustls, not the system's OpenSSL, so it's unaffected by
the host's TLS version. This matters because stock macOS Python fails the
handshake to the gateway.

Building on a crowded VM. `CARGO_BUILD_JOBS=2` and `codegen-units = 2` cap
memory use during compilation. Raise them if the VM has memory to spare.
