# Third-party notices

SchoolScribe's own code is original and MIT-licensed (see LICENSE). It uses the following third-party models and libraries, each under
its own licence. Models are downloaded on first use and are not modified.

## AI models
| Model | Used for | Licence | Source |
|---|---|---|---|
| NVIDIA Parakeet TDT 0.6B v3 (int8, sherpa-onnx export) | Speech to text | CC-BY-4.0 — © NVIDIA | github.com/k2-fsa/sherpa-onnx releases (`asr-models`) |
| Silero VAD | Detecting speech | MIT — © Silero Team | github.com/k2-fsa/sherpa-onnx releases (`asr-models`) |
| Liquid AI LFM2-2.6B-Transcript, GGUF Q4_K_M | Writing minutes of English meetings | LFM Open License v1.0 — © Liquid AI (free for organisations under US$10M annual revenue; see https://www.liquid.ai/lfm-license) | huggingface.co/LiquidAI/LFM2-2.6B-Transcript-GGUF |
| Google Gemma 4 E2B instruct, GGUF Q4_K_M | Minutes of French meetings, emails, answers, summary tools | Apache 2.0 — © Google | SchoolScribe's GitHub release (`models-v1`) |
| WeSpeaker ResNet34 (VoxCeleb, LM) | Telling speakers apart | CC-BY-4.0 — © WeNet community | github.com/k2-fsa/sherpa-onnx releases (`speaker-recongition-models`) |

CC-BY-4.0 requires attribution: the models above are used under https://creativecommons.org/licenses/by/4.0/.

## Main libraries
| Library | Licence |
|---|---|
| Tauri 2 | MIT / Apache 2.0 |
| sherpa-onnx (and the bundled ONNX Runtime) | Apache 2.0 (sherpa-onnx), MIT (ONNX Runtime) |
| llama.cpp via llama-cpp-2 | MIT |
| cpal, rubato, hound | Apache 2.0 / MIT |
| rusqlite (with SQLite, public domain) | MIT |
| reqwest, tokio, serde, anyhow, uuid | MIT / Apache 2.0 |
| windows-rs (`windows`, `windows-sys`; Windows API bindings for audio sessions and file deletion) | MIT / Apache 2.0 |
| React, Vite, Tailwind CSS, lucide-react | MIT (lucide: ISC) |

Full licence texts are included with each package in its source distribution.
