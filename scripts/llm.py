"""Playground LLM CMS AI. Stdlib saja, tanpa dependency.

  ./scripts/llm.py ask "pertanyaan"     chat streaming, lihat token datang bertahap
  ./scripts/llm.py loop "pertanyaan"    agent loop penuh: tool call -> hasil tool -> jawaban akhir
  ./scripts/llm.py raw "pertanyaan"     tampilkan NDJSON mentah per baris
"""
import json, os, sys, time, urllib.request, urllib.error

def _ensure_modern_tls():
    import ssl
    if not ssl.OPENSSL_VERSION.startswith("LibreSSL"):
        return
    if os.environ.get("_LLM_TLS_REEXEC"):
        sys.exit(f"ERROR: {sys.executable} memakai {ssl.OPENSSL_VERSION} (tanpa TLS 1.3).\n"
                 "Pasang Python modern, mis. 'brew install python3'.")
    import glob, subprocess
    for cand in sorted(glob.glob("/opt/homebrew/bin/python3.1*"), reverse=True) + \
                ["/opt/homebrew/bin/python3", "/usr/local/bin/python3"]:
        if not os.path.exists(cand):
            continue
        try:
            v = subprocess.run([cand, "-c", "import ssl;print(ssl.OPENSSL_VERSION)"],
                               capture_output=True, text=True, timeout=10).stdout
        except Exception:
            continue
        if v.startswith("OpenSSL"):
            os.environ["_LLM_TLS_REEXEC"] = "1"
            os.execv(cand, [cand] + sys.argv)
    sys.exit(f"ERROR: tidak menemukan Python dengan OpenSSL modern ({ssl.OPENSSL_VERSION} "
             "tidak mendukung TLS 1.3). Jalankan 'brew install python3'.")

_ensure_modern_tls()

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


def load_env():
    path = os.path.join(ROOT, ".env")
    if not os.path.isfile(path):
        sys.exit("ERROR: .env tidak ditemukan.")
    env = {}
    with open(path) as f:
        for line in f:
            line = line.strip()
            if line and not line.startswith("#") and "=" in line:
                k, v = line.split("=", 1)
                env[k.strip()] = v.strip().strip('"').strip("'")
    for k in ("OLLAMA_URL", "OLLAMA_API_KEY", "OLLAMA_MODEL"):
        if not env.get(k):
            sys.exit(f"ERROR: {k} belum diisi di .env")
    return env


ENV = load_env()
BASE, KEY, MODEL = ENV["OLLAMA_URL"], ENV["OLLAMA_API_KEY"], ENV["OLLAMA_MODEL"]

DEVICES = [
    {"id": "a1", "name": "TV Lobi", "status": "offline"},
    {"id": "a2", "name": "TV Kasir", "status": "online"},
    {"id": "a3", "name": "TV Ruang Tunggu", "status": "offline"},
]

TOOLS = [{
    "type": "function",
    "function": {
        "name": "list_devices",
        "description": "Daftar device/TV. Bisa difilter status.",
        "parameters": {
            "type": "object",
            "properties": {
                "status": {"type": "string", "enum": ["online", "offline"]},
                "q": {"type": "string"},
            },
        },
    },
}]


def exec_list_devices(args):
    """Handler tool. Validasi argumen dulu, jangan percaya keluaran LLM."""
    status = args.get("status")
    if status is not None and status not in ("online", "offline"):
        raise ValueError(f"status tidak valid: {status!r}")
    q = args.get("q")
    if q is not None and not isinstance(q, str):
        raise ValueError("q harus string")
    rows = DEVICES
    if status:
        rows = [d for d in rows if d["status"] == status]
    if q:
        rows = [d for d in rows if q.lower() in d["name"].lower()]
    return rows


HANDLERS = {"list_devices": exec_list_devices}


def post_chat(messages, stream=True, tools=None):
    body = {
        "model": MODEL,
        "think": False,
        "stream": stream,
        "keep_alive": "1h",
        "options": {"num_ctx": 8192, "temperature": 0.2},
        "messages": messages,
    }
    if tools:
        body["tools"] = tools
    req = urllib.request.Request(
        f"{BASE}/api/chat",
        data=json.dumps(body).encode(),
        headers={"Authorization": f"Bearer {KEY}", "Content-Type": "application/json"},
        method="POST",
    )
    class NoRedirect(urllib.request.HTTPRedirectHandler):
        def redirect_request(self, *a, **kw):
            return None
    opener = urllib.request.build_opener(NoRedirect)
    try:
        return opener.open(req, timeout=120)
    except urllib.error.HTTPError as e:
        detail = e.read().decode(errors="replace")[:500]
        src = "gateway" if '"detail"' in detail else "ollama"
        sys.exit(f"\nHTTP {e.code} dari {src}: {detail}")


def stream_lines(resp):
    """Baca NDJSON baris per baris. Lempar error kalau stream putus tanpa done."""
    done = False
    for raw in resp:
        line = raw.decode("utf-8", "replace").strip()
        if not line:
            continue
        obj = json.loads(line)
        if "error" in obj:                     
            raise RuntimeError(f"error dari LLM: {obj['error']}")
        yield obj
        if obj.get("done"):
            done = True
    if not done:
        raise RuntimeError("stream putus tanpa done:true -> perlakukan sebagai GAGAL")


def cmd_ask(prompt):
    t0 = time.time()
    resp = post_chat([{"role": "user", "content": prompt}])
    chunks = 0
    for obj in stream_lines(resp):
        piece = obj.get("message", {}).get("content", "")
        if piece:
            sys.stdout.write(piece)
            sys.stdout.flush()
            chunks += 1
        if obj.get("done"):
            evalc = obj.get("eval_count", 0)
            # print(f"\n\n[selesai: {obj.get('done_reason')} | {chunks} chunk | "
            #       f"{evalc} token | {time.time() - t0:.1f}s]")


def cmd_raw(prompt):
    resp = post_chat([{"role": "user", "content": prompt}])
    for i, obj in enumerate(stream_lines(resp), 1):
        print(f"{i:>3} | {json.dumps(obj, ensure_ascii=False)[:200]}")


def cmd_loop(prompt, max_iter=5):
    """Agent execution loop: persis alur bagian 6 agent.md."""
    messages = [
        {"role": "system", "content":
         "Kamu asisten CMS. Gunakan tools yang tersedia untuk menjawab pertanyaan "
         "tentang device/TV. Jawab singkat dalam bahasa Indonesia."},
        {"role": "user", "content": prompt},
    ]
    for it in range(1, max_iter + 1):
        print(f"\n--- iterasi {it} -> LLM ---")
        resp = post_chat(messages, stream=False, tools=TOOLS)
        data = json.loads(resp.read().decode())
        if "error" in data:
            sys.exit(f"error dari LLM: {data['error']}")
        msg = data["message"]
        calls = msg.get("tool_calls") or []

        if not calls:
            print("jawaban akhir:\n")
            print(msg.get("content", "").strip())
            print(f"\n[{it} iterasi, done_reason={data.get('done_reason')}]")
            return

        messages.append(msg)                     
        for call in calls:
            fn = call["function"]
            name = fn["name"]
            args = fn.get("arguments") or {}     
            print(f"  tool call   : {name}({json.dumps(args, ensure_ascii=False)})")

            if name not in HANDLERS:            
                result = {"error": "tool tidak terdaftar"}
            else:
                try:
                    result = HANDLERS[name](args)
                except ValueError as e:
                    result = {"error": f"argumen tidak valid: {e}"}
            content = json.dumps(result, ensure_ascii=False)
            if len(content) > 4000:             
                content = content[:4000] + "...(dipotong)"
            print(f"  hasil tool  : {content}")
            messages.append({"role": "tool", "tool_name": name, "content": content})
    print(f"\n[berhenti: batas {max_iter} iterasi tercapai]")


if __name__ == "__main__":
    if len(sys.argv) < 2 or sys.argv[1] in ("-h", "--help"):
        print(__doc__)
        sys.exit(0)
    cmd = sys.argv[1]
    arg = " ".join(sys.argv[2:]).strip()
    fns = {"ask": cmd_ask, "raw": cmd_raw, "loop": cmd_loop}
    if cmd not in fns:
        sys.exit(f"perintah tidak dikenal: {cmd}\n{__doc__}")
    if not arg:
        sys.exit(f"ERROR: perintah '{cmd}' butuh pertanyaan.\ncontoh: ./scripts/llm.py {cmd} \"TV mana yang offline?\"")
    try:
        fns[cmd](arg)
    except (RuntimeError, KeyboardInterrupt) as e:
        sys.exit(f"\nGAGAL: {e}")
