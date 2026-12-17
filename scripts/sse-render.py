#!/usr/bin/env python3
"""Membaca SSE dari stdin dan menampilkannya sebagai percakapan.

Menyimpan conversation_id ke file yang disebut argumen pertama.
"""
import json
import sys

session_file = sys.argv[1] if len(sys.argv) > 1 else None
event = None
got_text = False

for line in sys.stdin:
    line = line.rstrip("\n")
    if line.startswith("event: "):
        event = line[7:]
        continue
    if not line.startswith("data: "):
        continue
    try:
        data = json.loads(line[6:])
    except json.JSONDecodeError:
        continue

    if event == "session":
        cid = data["conversation_id"]
        if session_file:
            with open(session_file, "w") as f:
                f.write(cid)
        print("[session " + cid[:8] + "]")
    elif event == "queued":
        print("[menunggu giliran, posisi " + str(data["position"]) + "]")
    elif event == "delta":
        sys.stdout.write(data["text"])
        sys.stdout.flush()
        got_text = True
    elif event == "tool_start":
        print("\n[tool " + data["name"] + " dijalankan]")
    elif event == "tool_end":
        print("[tool " + data["name"] + " " + data["status"] + "]")
    elif event == "done":
        print("\n\n[selesai: " + data["reason"] + "]")
    elif event == "error":
        print("\n\n[GAGAL " + data["code"] + "] " + data["message"])

if not got_text:
    print("[tidak ada teks jawaban yang diterima]")
