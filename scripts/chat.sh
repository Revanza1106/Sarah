set -uo pipefail
cd "$(dirname "$0")/.."

BASE="${AI_BASE:-http://localhost:8086}"
USER_ID="${USER_ID:-u-local}"
TOOLS="${TOOLS:-}"
SESSION_FILE=".chat-session"

if [ "${1:-}" = "-n" ]; then
  rm -f "$SESSION_FILE"
  shift
fi

[ $# -ge 1 ] || { sed -n '2,9p' "$0" | sed 's/^# \{0,1\}//'; exit 1; }
MESSAGE="$*"

TOKEN=$(./scripts/mint-token.py "$USER_ID" $TOOLS) || exit 1
CID=""
[ -f "$SESSION_FILE" ] && CID=$(cat "$SESSION_FILE")

BODY=$(MESSAGE="$MESSAGE" CID="$CID" python3 -c '
import json, os
body = {"message": os.environ["MESSAGE"]}
if os.environ.get("CID"):
    body["conversation_id"] = os.environ["CID"]
print(json.dumps(body))
')

curl -sN --max-time 180 -X POST "$BASE/ai/chat" \
  -H "Authorization: Bearer $TOKEN" \
  -H 'Content-Type: application/json' \
  -d "$BODY" \
| ./scripts/sse-render.py "$SESSION_FILE"
