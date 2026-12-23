"""Capture a bounded public counting fixture from local Ollama."""
import http.client
import json
import re
import sys

model = "qwen2.5-coder:0.5b"
request = dict(model=model, stream=True,
               prompt="Print the integers from 1 to 100 separated by spaces. Output only digits and spaces.",
               options=dict(num_predict=128, temperature=0, seed=42, num_ctx=2048))
conn = http.client.HTTPConnection("127.0.0.1", 11434, timeout=60)
conn.request("POST", "/api/generate", json.dumps(request), {"Content-Type": "application/json"})
response = conn.getresponse()
if response.status != 200:
    raise RuntimeError(f"Ollama returned {response.status}")
chunks = []
for _ in range(256):
    item = json.loads(response.readline(16384))
    part = item["response"]
    if part:
        if not re.fullmatch(r"[0-9 \n]{1,64}", part):
            raise ValueError("unexpected model output")
        chunks.append(part)
    if item["done"]:
        print(f"{model} tokens={item['eval_count']} chunks={len(chunks)}", file=sys.stderr)
        print(json.dumps(chunks))
        break
else:
    raise RuntimeError("missing generation terminator")
