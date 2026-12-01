"""One-time build tool: store OpenCV Zoo's YoutuReID in half precision; never used by the app.

Usage: python convert_person_reid.py person_reid_youtu_2021nov.onnx person_reid.onnx

The source is the unmodified file from OpenCV Zoo at revision
953d93cef45b6532d5fcdced815e6b5dae898d93 (SHA-256
0579683334d4b9440221606dcb461656dd0dc64143b18f48faedaced9b4f580d). Weights and
arithmetic become float16, the input and output stay float32, so the file is half
the size. The output is written only after ONNX Runtime gives the same person
descriptors as the original (cosine >= 0.9999 on varied inputs).
Requires onnx, onnxconverter-common, onnxruntime and numpy.
"""
from pathlib import Path
import hashlib
import sys

import numpy as np
import onnx
import onnxruntime as ort
from onnxconverter_common import float16

SOURCE_SHA256 = "0579683334d4b9440221606dcb461656dd0dc64143b18f48faedaced9b4f580d"

source, destination = Path(sys.argv[1]), Path(sys.argv[2])
digest = hashlib.sha256(source.read_bytes()).hexdigest()
if digest != SOURCE_SHA256:
    sys.exit(f"Unexpected source {digest}; expected the pinned OpenCV Zoo file")

half = float16.convert_float_to_float16(onnx.load(str(source)), keep_io_types=True)
converted = half.SerializeToString()

original = ort.InferenceSession(str(source), providers=["CPUExecutionProvider"])
candidate = ort.InferenceSession(converted, providers=["CPUExecutionProvider"])
random = np.random.default_rng(7)
for _ in range(8):
    x = random.normal(0.0, 1.0, (1, 3, 256, 128)).astype(np.float32)
    a = original.run(None, {"input": x})[0].ravel()
    b = candidate.run(None, {"input": x})[0].ravel()
    similarity = float(a @ b / np.linalg.norm(a) / np.linalg.norm(b))
    if similarity < 0.9999:
        sys.exit(f"Half precision changed the descriptor: cosine {similarity:.6f}")

destination.write_bytes(converted)
print(f"Wrote {destination} ({len(converted):,} bytes, SHA-256 {hashlib.sha256(converted).hexdigest()})")
