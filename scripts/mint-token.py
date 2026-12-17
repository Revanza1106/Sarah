#!/usr/bin/env python3
"""Membuat token chat HS256 untuk pengujian lokal.

Di produksi token ini diterbitkan Laravel, bukan script ini.

  ./scripts/mint-token.py u-123 list_devices get_device
"""
import base64, hashlib, hmac, json, os, sys, time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


def b64(data: bytes) -> str:
    return base64.urlsafe_b64encode(data).decode().rstrip("=")


def main() -> None:
    if len(sys.argv) < 2:
        sys.exit(__doc__)
    user_id, tools = sys.argv[1], sys.argv[2:]

    env_path = os.path.join(ROOT, "ai-service", ".env")
    secret = None
    with open(env_path) as f:
        for line in f:
            if line.startswith("JWT_SECRET="):
                secret = line.split("=", 1)[1].strip()
    if not secret:
        sys.exit("JWT_SECRET tidak ditemukan di ai-service/.env")

    header = {"alg": "HS256", "typ": "JWT"}
    payload = {"sub": user_id, "exp": int(time.time()) + 300, "tools": tools}

    signing_input = f"{b64(json.dumps(header).encode())}.{b64(json.dumps(payload).encode())}"
    sig = hmac.new(secret.encode(), signing_input.encode(), hashlib.sha256).digest()
    print(f"{signing_input}.{b64(sig)}")


if __name__ == "__main__":
    main()
