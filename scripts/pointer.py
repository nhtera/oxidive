#!/usr/bin/env python3
"""Local pointing model for Oxidive: Holo 3.1 0.8B on MLX, kept loaded.

Reads JSON lines on stdin: {"image": "/path/crop.png", "target": "the Save button"}
Writes JSON lines on stdout: {"x": 0-1000, "y": 0-1000, "ms": 123} or {"error": "..."}
The core starts it when Accessibility cannot name a click target and keeps it
running. Apple Silicon only; needs `pip install mlx-vlm`.
"""
import json
import re
import sys
import time

MODEL = "mlx-community/Holo-3.1-0.8B-8bit"
PROMPT = (
    "Localize an element on the GUI image according to the provided target and output a click position.\n"
    ' * You must output a valid JSON following the format: {{"x": <int 0-1000>, "y": <int 0-1000>}}\n'
    " Your target is: {target}"
)


def main():
    from mlx_vlm import generate, load
    from mlx_vlm.prompt_utils import apply_chat_template
    from mlx_vlm.utils import load_config

    model, processor = load(MODEL)
    config = load_config(MODEL)
    print(json.dumps({"ready": True}), flush=True)
    for line in sys.stdin:
        try:
            req = json.loads(line)
            t = time.perf_counter()
            prompt = apply_chat_template(processor, config, PROMPT.format(target=req["target"]), num_images=1)
            res = generate(model, processor, prompt, [req["image"]], max_tokens=32, temperature=0.0, verbose=False)
            text = getattr(res, "text", str(res))
            m = re.search(r"\{[^{}]*\}", text)
            p = json.loads(m.group(0)) if m else None
            if not p or "x" not in p or "y" not in p:
                raise ValueError(f"unparsed answer: {text[:60]!r}")
            out = {"x": int(p["x"]), "y": int(p["y"]), "ms": round((time.perf_counter() - t) * 1e3)}
        except Exception as e:  # one bad request must not end the helper
            out = {"error": str(e)[:200]}
        print(json.dumps(out), flush=True)


if __name__ == "__main__":
    main()
