set -uo pipefail
cd "$(dirname "$0")/.."

[ -f .env ] || { echo "ERROR: .env tidak ditemukan. Salin dari .env.example lalu isi OLLAMA_API_KEY."; exit 1; }
set -a; . ./.env; set +a
: "${OLLAMA_URL:?OLLAMA_URL belum diisi}"
: "${OLLAMA_API_KEY:?OLLAMA_API_KEY belum diisi}"
: "${OLLAMA_MODEL:?OLLAMA_MODEL belum diisi}"

AUTH=(-H "Authorization: Bearer ${OLLAMA_API_KEY}")
pass=0; fail=0
check() { # nama, expected, actual
  if [ "$2" = "$3" ]; then echo "  OK   $1 -> $3"; pass=$((pass+1));
  else echo "  GAGAL $1 -> dapat $3, harap $2"; fail=$((fail+1)); fi
}

echo "Base URL: ${OLLAMA_URL}"
echo "Model   : ${OLLAMA_MODEL}"
echo "API key : (${#OLLAMA_API_KEY} karakter, tidak ditampilkan)"
echo

echo "[A] Auth"
code=$(curl -s -o /dev/null -w '%{http_code}' --max-time 15 "${OLLAMA_URL}/api/tags")
check "tanpa key /api/tags" 401 "$code"
code=$(curl -s -o /dev/null -w '%{http_code}' --max-time 15 "${AUTH[@]}" "${OLLAMA_URL}/api/tags")
check "dengan key /api/tags" 200 "$code"

echo "[B] Model & capabilities"
show=$(curl -s --max-time 30 "${AUTH[@]}" "${OLLAMA_URL}/api/show" -d "{\"model\":\"${OLLAMA_MODEL}\"}")
if printf '%s' "$show" | grep -q '"tools"'; then echo "  OK   capabilities memuat 'tools'"; pass=$((pass+1));
else echo "  GAGAL capabilities tidak memuat 'tools'"; printf '  respons: %.300s\n' "$show"; fail=$((fail+1)); fi

echo "[C] Endpoint admin harus ditolak"
code=$(curl -s -o /dev/null -w '%{http_code}' --max-time 15 -X POST "${AUTH[@]}" "${OLLAMA_URL}/api/pull" -d '{"model":"x"}')
check "POST /api/pull" 403 "$code"

echo "[D] Streaming NDJSON"
body=$(cat <<JSON
{"model":"${OLLAMA_MODEL}","think":false,"stream":true,"keep_alive":"1h",
 "options":{"num_ctx":8192,"temperature":0.2},
 "messages":[{"role":"user","content":"Sebutkan angka 1 sampai 3 saja."}]}
JSON
)
out=$(curl -s --max-time 120 "${AUTH[@]}" -H 'Content-Type: application/json' \
      "${OLLAMA_URL}/api/chat" -d "$body")
lines=$(printf '%s\n' "$out" | grep -c . || true)
if printf '%s' "$out" | grep -q '"done":true'; then
  echo "  OK   stream selesai, ${lines} baris NDJSON"
  printf '%s\n' "$out" | tail -1 | cut -c1-200 | sed 's/^/  baris akhir: /'
  pass=$((pass+1))
else
  echo "  GAGAL tidak menerima done:true"; printf '  respons: %.300s\n' "$out"; fail=$((fail+1))
fi

echo "[E] Tool calling"
body=$(cat <<JSON
{"model":"${OLLAMA_MODEL}","think":false,"stream":false,"keep_alive":"1h",
 "options":{"num_ctx":8192,"temperature":0.2},
 "messages":[{"role":"user","content":"TV mana yang sedang offline?"}],
 "tools":[{"type":"function","function":{"name":"list_devices",
   "description":"Daftar device/TV. Bisa difilter status.",
   "parameters":{"type":"object","properties":{
     "status":{"type":"string","enum":["online","offline"]},
     "q":{"type":"string"}}}}}]}
JSON
)
tc=$(curl -s --max-time 120 "${AUTH[@]}" -H 'Content-Type: application/json' \
     "${OLLAMA_URL}/api/chat" -d "$body")
if printf '%s' "$tc" | grep -q '"tool_calls"'; then
  echo "  OK   model meminta tool call"
  printf '%s' "$tc" | tr ',' '\n' | grep -A2 -i 'tool_calls\|"name"\|status' | head -8 | sed 's/^/  /'
  pass=$((pass+1))
else
  echo "  GAGAL tidak ada tool_calls"; printf '  respons: %.400s\n' "$tc"; fail=$((fail+1))
fi

echo
echo "Hasil: ${pass} lulus, ${fail} gagal"
[ "$fail" -eq 0 ]
