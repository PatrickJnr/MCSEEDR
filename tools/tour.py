import json
import os
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
EXE = ROOT / "target" / "release" / "mcseedr-ui.exe"


def main():
    args = dict(enumerate(sys.argv[1:]))
    shots = Path(args.get(0, ROOT / "tools" / "tour.json"))
    out = Path(args.get(1, ROOT / "target" / "tour")).resolve()
    out.mkdir(parents=True, exist_ok=True)
    plan = out / "plan.json"
    plan.write_text(json.dumps({"out": str(out), "shots": json.loads(shots.read_text("utf-8"))}))
    env = dict(os.environ, MCSEEDR_TOUR=str(plan), MCSEEDR_WINDOW_SIZE=args.get(2, "1600x1000"))
    app = subprocess.Popen([EXE], env=env, stderr=subprocess.PIPE, text=True, errors="replace")
    for line in app.stderr:
        print(line, end="", flush=True)
    return app.wait()


if __name__ == "__main__":
    sys.exit(main())
