import json
import os
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch
from anp_recovery import Checkpoints

BIN = os.path.join(os.environ.get("CARGO_TARGET_DIR", "target"), "debug/ai-native-protocol")
LIVE = Path("examples/live.json").read_bytes()
RUN = json.loads(LIVE)
FIRST = json.dumps(dict(RUN, events=RUN["events"][:3])).encode()


class Recovery(unittest.IsolatedAsyncioTestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.path = Path(work.name)/"progress.db"

    def test_prefix(self):
        self.assertEqual(Checkpoints(self.path,BIN).acknowledge("a",FIRST),3)
        db = Checkpoints(self.path,BIN)
        self.assertEqual(db.pending("a",LIVE),RUN["events"][3:])
        self.assertEqual(db.pending("b",LIVE),RUN["events"])
        for wrong in (b"{}", LIVE.replace(b'"ms":23',b'"ms":24'), LIVE.replace(b'codex',b'other')):
            with self.assertRaises(ValueError):
                db.acknowledge("a",wrong)
        self.assertEqual(db.acknowledge("a",LIVE),2)
        self.assertEqual(db.acknowledge("a",FIRST),0)
        self.assertEqual(db.pending("a",LIVE),[])

    async def test_restart_after_handler_failure(self):
        async def stream(*args,**kwargs):
            for data in (FIRST,FIRST,LIVE):
                yield data
        calls = []
        async def handler(run, events):
            calls.append([e["seq"] for e in events])
            if len(calls)==2:
                raise RuntimeError("interrupted")
        with patch("anp_recovery.subscribe",stream):
            with self.assertRaises(RuntimeError):
                await Checkpoints(self.path,BIN).consume(None,None,42,"peer",handler)
            await Checkpoints(self.path,BIN).consume(None,None,42,"peer",handler)
        self.assertEqual(calls,[[1,2,3],[4,5],[4,5]])


if __name__ == "__main__":
    unittest.main()
