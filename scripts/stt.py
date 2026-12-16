#!/usr/bin/env python3
"""On-device speech-to-text for Oxidive: Whisper on MLX, kept loaded.

Reads JSON lines on stdin: {"audio": "/path/speech.raw", "language": "vi" | null,
"prompt": "names likely to be spoken"}
(raw PCM16 mono 16 kHz). Writes {"text": "...", "ms": 123} or {"error": "..."}.
The voice never leaves the Mac. Needs `pip install mlx-whisper`; the model
downloads once from Hugging Face on first start.
"""
import json
import sys
import time

MODEL = "mlx-community/whisper-large-v3-turbo"


def main():
    import numpy as np
    import mlx_whisper

    # Load once (and download on first use) before saying ready.
    silence = np.zeros(16000, dtype=np.float32)
    mlx_whisper.transcribe(silence, path_or_hf_repo=MODEL)
    print(json.dumps({"ready": True}), flush=True)
    for line in sys.stdin:
        try:
            req = json.loads(line)
            t = time.perf_counter()
            pcm = np.fromfile(req["audio"], dtype="<i2").astype(np.float32) / 32768.0
            opts = {"path_or_hf_repo": MODEL, "condition_on_previous_text": False}
            if req.get("language"):
                opts["language"] = req["language"]
            # Names likely to be spoken (apps, controls on screen), so
            # Whisper spells "Bluetooth" rather than "Youtube".
            if req.get("prompt"):
                opts["initial_prompt"] = req["prompt"]
            res = mlx_whisper.transcribe(pcm, **opts)
            out = {"text": res.get("text", "").strip(), "language": res.get("language"), "ms": round((time.perf_counter() - t) * 1e3)}
        except Exception as e:  # one bad request must not end the helper
            out = {"error": str(e)[:200]}
        print(json.dumps(out, ensure_ascii=False), flush=True)


if __name__ == "__main__":
    main()
