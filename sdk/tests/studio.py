"""Run with the path to AIDE packages/studio/dist/live.js."""
import json
import os
import subprocess
import sys
import time
from anp_studio import Studio

with subprocess.Popen(["node", "sdk/tests/studio.mjs", sys.argv[1]], stdout=subprocess.PIPE) as p:
    try:
        client = Studio(f"http://127.0.0.1:{int(p.stdout.readline())}", "fixture")
        step = dict(agent="ollama", model="fixture", task="test")
        for action, expected in (("approve", "completed"), ("cancel", "cancelled")):
            run = client.start([step, step])
            for state in ("waiting", expected):
                for _ in range(50):
                    data = client.snapshot()
                    if data["events"][-1]["kind"] == state:
                        break
                    time.sleep(.05)
                assert data["run"] == run and data["events"][-1]["kind"] == state
                subprocess.run([os.getenv("CARGO_TARGET_DIR","target")+"/debug/ai-native-protocol","inspect-run"],
                               input=json.dumps(data).encode(), check=True)
                if state == "waiting":
                    client.command(action,run,0)
    finally:
        p.terminate()
