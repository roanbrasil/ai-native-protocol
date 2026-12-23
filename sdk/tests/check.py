"""Compare five encoders and decoders using Rust's negotiated reference path."""
import subprocess
import sys
from pathlib import Path

tmp, rust = sys.argv[1:]
root = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(root / "sdk/python"))
import ai_native

def run(args, data):
    r = subprocess.run(args, input=data, capture_output=True, timeout=15)
    if r.returncode:
        raise ValueError(r.stderr[:300])
    return r.stdout

def call(lang, op, data):
    args = [op, str(code), policy]
    if lang == "python":
        fn = ai_native.encode if op == "pack" else ai_native.decode
        return fn(code, 42, data, policy == "zlib")
    if lang == "rust":
        return run([rust, "binary", op, name, policy, hello, "42"], data)
    if lang == "go":
        return run([tmp+"/check", *args], data)
    if lang == "java":
        return run(["java", "-cp", tmp, "Check", *args], data)
    return run(["node", "-e", """
        const [p,op,c,z]=process.argv.slice(1)
        const api=require(p+'/ai-native.js')
        const fn=op==='pack'?api.encode:api.decode
        process.stdout.write(fn(Number(c),42,require('fs').readFileSync(0),z==='zlib'))
    """, tmp, *args], data)

languages = ["rust","python","go","java","typescript"]
pairs = 0
hello = Path(tmp) / "peer.json"
for code, name in enumerate(("decision","live","offer"),1):
    payload=(root/"examples"/(("split" if code==1 else name)+".json")).read_bytes()
    for policy in ("plain","zlib"):
        hello.write_bytes(run([rust,"binary","hello",name,policy],b""))
        for lang in languages:
            frame=call(lang,"pack",payload)
            assert bool(frame[3]&128)==(policy=="zlib" and code!=3),lang
            for target in languages:
                assert call(target,"unpack",frame)==payload,(lang,target)
                pairs+=1
        invalid = [frame[:-1],frame[:2]+b"\x02"+frame[3:],frame[:4]+bytes(4)+frame[8:],
                    frame[:12]+b"\xff"*4+frame[16:]]
        if frame[3] & 128:
            invalid.append(frame[:8]+(len(frame)-15).to_bytes(4,"big")+frame[12:]+b"x")
            invalid.append(frame[:12]+(len(payload)-1).to_bytes(4,"big")+frame[16:])
        for bad in invalid:
            for target in languages:
                try:
                    call(target,"unpack",bad)
                except ValueError:
                    continue
                raise AssertionError((target,"accepted invalid frame"))
print(pairs, "cross-language frame round trips passed")
