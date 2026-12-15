# AI

Shared AI types, capabilities, tasks, and resource access for inference.
Concrete models live in `nim-models`, and composed pipelines live in `nim-runtime`.

## Pipelines

```mermaid
flowchart LR
    Input --> Pipeline
    Pipeline --> Model
    Model --> Task
    Task --> Result
```

## Models

```mermaid
flowchart LR
    Model["Model reference"] --> Resolve["Resolve model"]
    Resolve --> Load["Load model"]

    Load --> Source["Open resource source"]
    Source --> Config["Read model configuration"]
    Source --> Architecture["Select model architecture"]
    Source --> Weights["Load model weights"]
    Source --> Metadata["Load tokenizer or image preprocessing"]

    Architecture --> Assemble["Assemble model"]
    Weights --> Assemble
    Metadata --> Assemble

    Assemble --> Ready["Ready model"]
    Ready --> Context["Attach runtime context"]
    Context --> Capabilities["Expose supported capabilities"]

    Capabilities --> Embed["Embeddings"]
    Capabilities --> Classify["Text classification"]
    Capabilities --> TokenClassify["Token classification"]
    Capabilities --> Generate["Text generation"]
    Capabilities --> VisionClassify["Image classification"]
```

## Resources

```mermaid
flowchart LR
    Resource["Resource reference"] --> Source{Source type}
    Source --> Local["Local files"]
    Source --> Cache["Local cache"]
    Source --> Remote["Remote repository"]
    Remote --> Download["Download asset"]
    Download --> Cache
    Local --> Asset["Resolved asset"]
    Cache --> Asset
```

## Burn execution

The Burn-backed model implementations in `nim-models` read `NIM_DEVICE` and
`NIM_MODEL_PRECISION` when they load. `NIM_DEVICE=auto` tries Vulkan on Linux or
Metal on macOS and falls back to CPU if initialization fails. Set it to `cpu`,
`vulkan`, or `metal` to require a specific device; an unavailable requested
device returns an error. Linux Vulkan requires a compatible GPU, Vulkan loader
and driver, and permission to access its render device. Vulkan adapters reported
as CPUs are excluded from GPU selection. Metal requires macOS
and a Metal-capable GPU; real-hardware validation is still needed.

Linux enables Burn's native Vulkan feature, which provides the SPIR-V compiler
and its `tracel-ash` dependency. Burn can fall back to WGSL when the native
compiler is unavailable; the selected runtime and adapter are logged during
device initialization. On Linux, the active GPU performance policy can be read
from `/sys/class/drm/card*/device/power_dpm_force_performance_level` and CPU
governors from `/sys/devices/system/cpu/cpu*/cpufreq/scaling_governor` when
those files are present. Nim does not change these system settings.
Native BF16 support depends on Vulkan device features;
the Radeon 8060S driver used for development does not expose BF16 shader storage.
When native BF16 storage is unavailable, the loader can retain weights packed
in I32 and widen them to FP32 on the selected device for operations. A
kernel-level diagnostic checked all 65,536 BF16 bit patterns on CPU and Vulkan
and found bit-exact results. The diagnostic did not record the Vulkan adapter
or compiler and does not establish model-level correctness, quality, or
performance; those still require validation on the intended hardware and
workload. The `NIM_DEVICE=rocm` setting is no longer supported.
Burn's optional fusion feature is not enabled. Resolving it with the configured
vendored source requires additional packages, including `burn-remote`. A
temporary offline vendor overlay resolved fusion and autotuning without a lock
file change; a build and execution validation are still required before enabling
either feature.

### Execution feature audit

The dependency uses Burn 0.22.1 with default features disabled. The enabled
features are `std`, `cpu`, `flex`, `extension`, `rayon`, `cubecl`,
`safetensors`, `pytorch`, and `linalg`. `cubecl` supplies the packed BF16 widening kernel.
Rayon can use multiple CPU threads for Flex operations; `RAYON_NUM_THREADS`
can limit its thread pool when several services share the machine. Its effect
on the current CPU workloads has not been benchmarked.
The storage formats enable `store`; `vulkan` and its `wgpu` dependency are
enabled on Linux, `metal` and its `wgpu` dependency on macOS, and `signal` for
`nim-models` audio. The
extension feature makes the backend and checked primitive conversion APIs
available. `ComputeDevice` and `ModelPrecision` have been removed; callers
use Burn device and dtype values with `device`, `precision`,
and async `select_device` instead. `None` requests automatic selection. On
Linux, an explicit Vulkan request is represented by `DeviceType::Vulkan`; the
selected device is pinned to Vulkan during initialization.
The migration also removed the former public Candle-based `DetrModel`,
`MobileNetV2`, and BART encoder, decoder, layer, and positional-embedding
exports. Callers should load those architectures through their model loaders
and capabilities instead.

The inventory below covers the public Burn 0.22.1 features. **Enabled** means
selected directly or transitively for the stated configuration; **Applicable**
means a possible future option that is currently disabled and needs evaluation;
**Rejected** means disabled for the current scope; **Blocked** identifies a
present resolution obstacle, not a permanent prohibition. `?` in the pinned
manifest forwards a feature only when its optional dependency is already active.
The Linux entries were checked with offline Cargo feature trees; macOS entries
follow the target-specific manifest and have not been hardware-validated.

| Feature | Status | Role or dependency |
| --- | --- | --- |
| `std` | Enabled | Standard library support; forwards to active Burn components. |
| `cpu` | Enabled | CubeCL CPU backend; enables `burn-core/cpu`. |
| `flex` | Enabled | Flex CPU backend via `burn-core/flex`. |
| `extension` | Enabled | Enables backend extension and dispatch APIs. |
| `cubecl` | Enabled | Supplies the packed BF16 widening kernel. |
| `safetensors` | Enabled | Enables `store` and SafeTensors loading. |
| `pytorch` | Enabled | Enables `store` and PyTorch loading. |
| `store` | Enabled | Transitive dependency of the two source formats; supplies Burnpack. |
| `vulkan` | Enabled on Linux | Enables `wgpu` and the native Vulkan backend. |
| `metal` | Enabled on macOS | Enables `wgpu` and the Metal backend. |
| `wgpu` | Enabled on Linux and macOS | Transitive dependency of `vulkan` and `metal`. |
| `signal` | Enabled with Nim audio | Adds `burn-signal` for supported audio preprocessing. |
| `autotune` | Applicable | Kernel tuning needs device-specific correctness and performance evaluation. |
| `autotune-checks` | Applicable | Tuning checks need evaluation with tuning and target devices. |
| `persistence` | Applicable | Forwards persistence to Burn core and active CubeCL; cache behavior needs evaluation. |
| `tracing` | Enabled | Forwards instrumentation to core, active CubeCL, and other active components. Service subscribers currently filter Burn targets, so enabling this feature alone does not expose detailed Burn spans. |
| `simd` | Applicable | Flex CPU optimization depends on hardware and workload. |
| `rayon` | Enabled | Enables Flex CPU parallelism; it does not affect Vulkan or the CubeCL CPU backend. |
| `x86-v4` | Applicable | CPU instructions depend on target hardware. |
| `apple-amx` | Applicable | Experimental CPU acceleration needs hardware evaluation. |
| `template` | Applicable | No current operation requires a hand-written backend template. |
| `vision` | Applicable | Adds `burn-vision`; current image operations lack validated replacements. |
| `linalg` | Enabled | Supplies vector norm for BERT embedding normalization. |
| `fusion` | Evaluation | Enables `ir` and fusion forwarding; an isolated offline overlay resolves its missing dependencies, but build, execution, quality, and performance validation remain. |
| `ir` | Applicable | Disabled directly; enabled transitively by `fusion`. |
| `capture` | Rejected | Capture is non-executing and is not needed for the current inference path. |
| `network` | Rejected | Nim supplies repository downloads. |
| `cuda` | Rejected | Outside the selected backend scope. |
| `rocm` | Rejected | Outside the selected backend scope. |
| `webgpu` | Rejected | Browser WebGPU is outside the selected backend scope; it would also enable `wgpu`. |
| `tch` | Rejected | LibTorch backend is outside the selected scope and deprecated. |
| `ndarray` | Rejected | NdArray backend is outside the selected scope and deprecated. |
| `accelerate` | Rejected | Configures NdArray's BLAS backend. |
| `blas-netlib` | Rejected | Configures NdArray's BLAS backend. |
| `openblas` | Rejected | Configures NdArray's BLAS backend. |
| `openblas-system` | Rejected | Configures NdArray's BLAS backend. |
| `autodiff` | Rejected | Automatic differentiation is outside inference. |
| `optim` | Rejected | Optimizers are outside inference; enables `autodiff`. |
| `train` | Rejected | Training is outside inference; enables `optim` and `dataset`. |
| `rl` | Rejected | Reinforcement learning is outside inference. |
| `tui` | Rejected | Optional training interface is outside inference. |
| `metrics` | Rejected | Optional training metrics are outside inference. |
| `dataset` | Rejected | Dataset support is outside inference. |
| `audio` | Rejected | Dataset audio is separate from the enabled `signal` feature. |
| `sqlite` | Rejected | Optional dataset storage is outside inference. |
| `sqlite-bundled` | Rejected | Optional dataset storage is outside inference. |
| `remote` | Rejected | Remote execution is outside the native-device deployment. |
| `remote-websocket` | Rejected | Remote transport is outside scope; enables `remote`. |
| `remote-server` | Rejected | Remote server is outside scope; enables `remote`. |
| `default` | Rejected | Enables `std`, `optim`, and component defaults beyond the selected features. |
| `doc` | Rejected | Enables `default`, `train`, `linalg`, `rl`, `signal`, and `vision` for documentation. |

The flags above forward the same-named `burn-core` feature except `cubecl`,
`linalg`, `metrics`, `optim`, `pytorch`, `rl`, `safetensors`, `signal`,
`store`, `train`, and `tui`. The backend flags `cpu`, `cuda`, `flex`, `metal`,
`rocm`, `tch`, `vulkan`, `webgpu`, and `wgpu` also forward their names to
already-active `burn-linalg`, `burn-signal`, and `burn-vision`; `ndarray`
forwards only to active `burn-linalg`, and `remote` to active `burn-linalg`
and `burn-signal`. `capture` forwards to active linalg and signal; `fusion`
to active linalg, signal, and vision; `autodiff` and `autotune` to active
signal; and `persistence` to active CubeCL. `tracing` forwards to Burn NN and
active CubeCL, linalg, signal, vision, and optim. `metrics` and `tui` forward
only to active Burn Train. `rl` directly enables Burn RL and forwards to
active Burn Train; `pytorch` and `safetensors` enable `store` and its matching
format feature. `remote-server` forwards to active `burn-signal/router` and
`remote-websocket` to active `burn-signal/remote-websocket`. `std`, `default`,
and `doc` also forward to active components as specified in the manifest.
Other direct relationships are shown in the table.

The current model loader uses Burn's SafeTensors, PyTorch, and Burnpack stores
and deferred Burnpack writer. PyTorch adapters cannot be applied blindly:
Nim's linear parameters retain checkpoint `[output, input]` order and are
transposed at execution. Burn's rotary module uses adjacent pairs, whereas
Qwen uses split halves, so a replacement must preserve the layout, theta, and
cache offsets. Burn's signal FFT currently requires a power-of-two length;
Whisper's 400-point transform therefore retains its compatible implementation.
DistilBERT's `gelu` currently uses the tanh approximation from the previous
implementation; replacing it with the exact checkpoint convention needs a
task-quality comparison.
Burn also provides `Gru` and `BiGru`, but the CNN8RNN and AudioCap checkpoints
store fused reset, update, and candidate gates. Their mapping to Burn's
separate parameters, including quantized and packed BF16 residency, has not
been validated; those models retain their checkpoint-compatible GRU paths.

### Architecture operation inventory

The implementations below use Burn tensor operations and the shared parameter
loader. The listed model-specific code remains where checkpoint mappings,
generation state, preprocessing, or supported precision behavior require it.
The checks described elsewhere in this document are limited samples: complete
output equivalence and performance across all precisions and backends have not
been established for any architecture in this table. In particular, Metal has
not been validated on hardware.

| Architecture | Burn operations used | Retained model-specific behavior and validation gap |
| --- | --- | --- |
| BERT and RoBERTa | FP32 transformer encoder, embedding, linear, layer normalization, activations, tensor matmul and softmax | Checkpoint prefixes, position IDs, pooling, classification and entity decoding remain model-specific. Other parameter precisions use the existing direct tensor path. MiniLM comparisons cover two inputs, not all tasks or checkpoints. |
| DistilBERT | Embedding, linear, layer normalization, activations, tensor matmul and softmax | Padding-mask convention, classifier and sentence splitting remain model-specific. Full checkpoint and task equivalence remains unverified. |
| BART | Embedding, linear, layer normalization, activations, tensor matmul and softmax | Position offsets, encoder and decoder masks, tied weights, generation and key/value caches remain model-specific. Cache and task equivalence across supported precisions remain unverified. |
| Qwen2 and Qwen3 | Embedding, FP32 linear modules, RMS normalization, activations and tensor attention | Split-half rotary positions, causal masks, grouped key/value expansion, caches, sampling and streaming remain model-specific. GGUF packed operations and model-level quality and performance require validation. |
| EmbeddingGemma | Embedding, linear, RMS normalization, activations, tensor matmul and softmax | Local and global split-half rotary positions, sliding masks, pooling and the checkpoint's dense projections remain model-specific. Complete task and precision equivalence remains unverified. |
| DETR | Convolution, pooling, linear, layer normalization, activations, tensor matmul and softmax | Checkpoint-compatible resizing, frozen batch normalization, positional encoding, attention and box decoding remain model-specific. Burn vision replacements and full task equivalence have not passed validation. |
| GIT | Convolution, embedding, linear, layer normalization, activations, tensor matmul and softmax | Image preprocessing, vision activation, multimodal causal mask and caption generation remain model-specific. Earlier FP32 comparisons are limited; updated mask and activation behavior require broader task validation. |
| MobileNet | Convolution, pooling and activations | Checkpoint preprocessing, padding, batch-normalization folding and classifier output remain model-specific. The earlier CPU fixture does not establish all-backend or task equivalence. |
| Whisper | Convolution, embedding, linear, layer normalization, activations, tensor matmul and softmax | The 400-point FFT, mel preprocessing, positional encoding, causal masks and transcription decoding remain model-specific. Full transcription and precision equivalence remain unverified. |
| CNN8RNN | Convolution, pooling, linear, activations and applicable Burn signal operations | Mel preprocessing, folded batch normalization, fused-gate GRU mapping and audio classification remain model-specific. Burn GRU substitution and full task equivalence remain unverified. |
| AudioCap | Convolution, pooling, embedding, linear, activations and applicable Burn signal operations | Checkpoint mel filters, folded batch normalization, fused-gate GRUs, attention and caption generation remain model-specific. Burn GRU substitution and full task equivalence remain unverified. |
| Parler and DAC | Embedding, linear, RMS normalization, convolution, transposed convolution, activations, tensor matmul and softmax | T5 relative positions, decoder masks and caches, codebook mappings, sampling and codec activation remain model-specific. Earlier FP32 comparisons and isolated INT4 checks do not establish synthesis quality or all-backend equivalence. |

The FP32 BERT encoder is constructed from the existing checkpoint loader's
validated tensors. Burn's in-place snapshot application aborts on a panic in
module mapping, so it is not used for this path. Lower-precision and quantized
parameters retain the direct tensor implementation to preserve their storage
and existing operation fallbacks. Burn's initial parameters are lazy and are
replaced by checkpoint values before inference; peak loading memory for large
checkpoints has not yet been measured.

Burn's optional vision feature provides operations such as non-maximum
suppression and geometric transforms, but the current image models do not
have a validated use for those operations. DETR does not apply non-maximum
suppression, and its fixed-point resize matches its checkpoint preprocessing.
Burn tensor interpolation is available without the vision feature, but its
resize and rounding semantics must be compared with each checkpoint before
replacing the existing image processors. Some Burn vision operations also use
CPU readback on CubeCL and do not accept quantized input.

`NIM_MODEL_PRECISION=auto|int4|int8|fp16|bf16|fp32` selects weight precision.
`auto` follows the source weights. Qwen `-GGUF` model IDs read GGUF weights
directly and reject explicit precision overrides; the companion non-GGUF
repository supplies model configuration and tokenizer data. Where the device supports them, FP16 and
BF16 linear operations run in the selected type, while numerically sensitive
operations may use FP32.

CPU convolution and CNN/AudioCap GRU operations use FP32 temporaries for
FP16 or BF16 weights. Operations that widen weights to FP32 report the
fallback; weights remain stored at their selected precision. In
two five-trial CPU FP16 MobileNet comparisons, the native-half candidate had
a 245 ms combined warm median versus 200 ms for FP32 compute, with the same
top label. The Qwen Vulkan benchmark and other services were active during
both runs. Native CPU half precision still needs broader validation; the
fallback remains in place until that validation is complete.
On Linux Vulkan, MobileNet uses FP16 convolution when the backend supports it.
A same-binary
five-trial comparison gave a 27.80 ms median for the FP32 path and 26.71 ms for
native FP16, a 3.9% improvement that did not meet the 5% adoption threshold.
Both runs selected the same top label for one dog image, and sampled memory was
similar. Two-job compilations overlapped both runs. This limited measurement
does not establish a portable performance reason to force FP32 on Linux GPUs.

For a four-input DistilBERT SST-2 CPU FP32 comparison, Burn's exact GELU kept
the same correct labels but had a 1.166 second median over five warm trials,
versus 1.003 seconds for the existing approximate GELU. The small sample and
overlapping compilation limit the result, but the exact operation did not meet
the latency gate and has not replaced the existing behavior.

Conversion caches are stored under `nim-burn` in the configured Nim cache
directory (or the platform cache directory when no Nim cache is configured).
The cache is keyed by source contents and precision. INT4 and INT8 matrices
remain quantized in memory and can be temporarily dequantized for an operation.
Small unaligned relative-attention bias tables retain their source precision;
unaligned projection matrices that cannot be quantized return an error.
Converted caches also have a versioned manifest that records the source hash,
precision, quantization policy, mapping version, framework version, and cache
checksum. Conversions use a per-source file lock and publish new files without
overwriting older caches. A cache created without a checksum is retained and
compared with a fresh conversion before reuse. Official Hugging Face snapshots
with content-addressed blobs can reuse a source digest after verifying each blob
and recording its file identity; changed files are rechecked. Local sources and
unverified repository layouts are hashed on each lookup. Cache integrity checks
also read the converted file.

INT4 and INT8 audio conversions keep the mel filterbank in its source
precision. Existing v9 audio caches are retained but rebuilt under the v10
audio mapping; unrelated v9 caches remain reusable. A filterbank already
quantized in its source file stays quantized because its original
floating-point values are unavailable. Explicit floating-point overrides still
cast the filterbank to the selected type.

CubeCL stores INT4 values packed; the CPU backend used for mixed BF16 and
quantized checkpoints stores each INT4 value in a byte. Small convolution
kernels need additional scales and padding; INT4 therefore
is not guaranteed to use less space than INT8. For the CPU test checkpoints,
MobileNet's source SafeTensors file was about 14 MiB, its INT4 cache 11 MiB,
and its INT8 cache 4.2 MiB. The CNN–GRU audio checkpoint was about 25 MiB,
with INT4 and INT8 caches of 20 MiB and 7 MiB respectively. These are file
sizes. The runtime and memory measurements below were captured before the
linear, normalization, attention, and audio preprocessing changes to use
more Burn operations; they do not measure the current implementation.
A CPU test that loaded and ran the 64×64 MobileNet fixture sequentially
at all five precisions reached a peak process RSS of about 279 MiB, including
temporary buffers and runtime overhead; that peak is not a per-precision
measurement.

Non-GGUF linear projections use Burn's quantized operation on CPU and for INT8
on accelerators. Non-GGUF accelerated INT4 projections currently dequantize each matrix
for the operation. An experimental packed CubeK path matched a small CPU
and Vulkan comparison, but a short warm Qwen3-4B run took 6.15 seconds
versus 2.58 seconds for the earlier path. The experimental path was removed;
direct packed INT4 projection for those weights remains an unresolved performance requirement.

Qwen GGUF uses separate packed block operations. Q4_K and Q6_K row lookup and
projection matched small CPU and Vulkan fixtures; full-model correctness,
additional formats, and performance remain unverified.
The known tokenizer vocabulary entries in the two cached Qwen GGUF files match
their companion tokenizers, but other GGUF/tokenizer combinations are not yet
validated automatically.
The GGUF block arithmetic is adapted from Candle 0.11.1; its Apache license is
included in `nim-models/LICENSE-CANDLE`.

Burn's current quantized embedding and selection paths expand block-quantized
weights before selecting rows. Qwen instead prepares packed row lookup when
loading its supported Q4S and Q8S layouts. Small comparisons against Burn's
full-dequantization result matched exactly on CPU and Vulkan. Metal and broader
checkpoint layout validation remain outstanding. Whisper uses
a 400-point FFT, which
Burn's power-of-two STFT does not support; the other audio frontends use
Burn STFT where their checkpoint window size permits it.
The CNN8RNN and AudioCap mel frontend reflects successive samples at the end
of a chunk. The previous frontend repeated its penultimate sample there, so
the last analysis frames can differ; broader task-output comparison remains
outstanding.

Qwen keeps its key/value tensors on the selected device and grows their
capacity geometrically. Burn's copy-on-write and alignment rules can still
require copies, and growth temporarily holds the previous and new buffers.
Grouped keys and values are broadcast before attention; the following reshape
may materialize them depending on their strides. Generation validates token
IDs before uploading them, and sampling reads the full vocabulary logits back
to the CPU. Its boolean attention mask uses Burn's
CubeCL attention fallback with the current feature set; unpadded single-token
decode omits the causal mask. Sampling and generation controls run on the CPU.
Requests have separate cache state and share a model lock; continuous
batching, speculative decoding, and reuse of prefixes across requests are not
implemented. These are potential optimization areas, not measured speedups.
Any replacement must preserve generation controls and pass the same output,
latency, and memory checks.

`NIM_GPU_MODE=responsive|throughput` controls GPU queue priority. The default
is `responsive` for Vulkan on Linux and `throughput` elsewhere. Responsive
Vulkan requests a low global-priority queue at initialization; unsupported
queue priority causes automatic device selection to fall back to CPU, while
explicit Vulkan selection returns an error. The workspace pins a CubeCL WGPU
fork for queue priority because the upstream release does not apply stream
priority hints to Vulkan. Cargo vendors that Git dependency for offline builds;
the generated vendor directory is not checked in. Metal uses its normal queue
and logs a warning when responsive mode is explicitly requested.

Queue priority is not a GPU utilization limit and cannot guarantee desktop
responsiveness. Qwen uses 512-token prefill chunks without per-layer locks,
sleeps, or forced synchronization. Measure desktop frame latency and response
latency on the intended system. The low-priority queue has initialized on a
Radeon 8060S; desktop frame latency and end-to-end performance with this
implementation have not yet been validated.

With the previous per-layer pacing, a short Vulkan INT4 Qwen3-4B run on the Radeon 8060S
averaged 46% system-wide GPU busy (64% maximum sampled) while generating a
four-token response in 5.7 seconds. Two concurrent runs averaged 55% busy
(64% maximum sampled), with response times of 5.8 and 9.4 seconds. These are
short observations of the whole GPU, including other applications, rather
than a guaranteed limit or a measure of desktop frame latency.

Before the current pacing change, on a Radeon 8060S, a short Vulkan INT4 Qwen3-4B run used
a 17-token prompt and produced four tokens per response. After one warm-up,
five responses averaged 1.56 output tokens per second including prefill; the
median time to the first streamed event was 1.44 seconds and median total time
was 2.58 seconds. The process peak RSS was about 584 MiB, excluding separately
accounted GPU allocations. This small-output run does not measure sustained
decode or establish a speedup against longer-prompt measurements.

The current chat request does not carry a trusted session scope for a reusable
prefix; the service also puts a fresh timestamp near the start of each prompt.
Safe, effective cross-request reuse therefore requires a caller-provided scope
and a stable prompt prefix.

For `parler-tts/parler-tts-mini-v1.1`, a first CPU INT8 conversion followed by
text encoding and decoding two audio frames reached about 4.63 GiB peak process
RSS. Its 3.5 GiB source checkpoint produced an approximately 1008 MiB INT8
cache; the INT4 cache was approximately 1.1 GiB because small convolution
weights use extra padding and scales. Reloading the INT4 cache and running
the same component inference reached about 1.95 GiB peak CPU process RSS.
Longer audio and GPU execution have different memory requirements.
For this checkpoint, centering each codebook output projection before
quantization preserves its softmax while improving INT4 resolution; the
centered first-codebook logits had about 0.96 cosine similarity to FP32 in
a single prefill comparison using the same activations.
On the Radeon 8060S, a cached INT4 run generated finite, nonzero audio for
`Hi.` in about 408 seconds while another speech run shared the GPU. This
check did not assess the intelligibility of the generated audio. A snapshot
of the other INT4 speech run showed about 3.15 GiB of GPU-accessible GTT
memory; this is not a peak measurement. That `Hello there.` run was stopped
after about 17 minutes without completing, with a peak CPU process RSS of
about 540 MiB.

On the tested Qwen2.5-1.5B checkpoint, INT4 next-token logits for the token
sequence `[1, 2, 3]` had cosine similarity of about 0.946 to FP32 and selected
the same highest-scoring token. This single prompt is a regression check, not
a general measure of model quality.

Before the current execution changes, five warm browser requests on the
Radeon 8060S completed in 21.8, 29.8, 31.8, 31.9, and 31.8 seconds. Each
produced three tokens, while the accumulated prompt grew from 1,064 to 1,140
tokens. These observations are not controlled comparisons: the prompts and
concurrent load differed. The recorded throughput, including prompt processing,
ranged from 0.196 to 0.206 output tokens per second. A comparable post-change
measurement and Metal hardware validation are still needed.

After the cache and prefill changes, but before the Vulkan switch, the same
ROCm browser workflow took 61.7 seconds for a cold response, including model
loading and first-time legacy-cache verification. Five subsequent warm
responses took 20.2, 30.3, 34.2, 30.2, and 30.2 seconds. Each produced three
tokens from prompts of 1,153 to 1,197 tokens. The changing conversation and
concurrent services prevent a controlled comparison with the earlier runs.
Process peak RSS since the restart was approximately 8.7 GiB for `nim-exec`,
3.5 GiB for `nim-text`, and 2.9 GiB for `nim-encode`, including conversion,
other models, and concurrent work. These are not isolated per-model peaks.

After switching to Vulkan on the same Radeon 8060S, a browser request with
cached converted weights completed in 31.7 seconds after a service restart;
the next completed in 25.3 seconds. Each produced three streamed tokens from
prompts of 1,157 and 1,161 tokens. Both response tasks completed, with no
redelivery observed. Process peak RSS since that restart was approximately
0.7 GiB for `nim-exec` and 2.5 GiB each for `nim-text` and `nim-encode`,
including other models and concurrent work. These two observations do not
establish a controlled performance comparison or a per-model memory peak.

On the previous Vulkan WGSL build, a separate Qwen3-4B INT4 run used a fixed
2,140-token prompt and generated 128 tokens per request. After one warm-up,
five runs averaged 1.31 output tokens per second including prompt processing,
and 9.18 seconds to the first recorded `Append` event. An estimate based on
that event was 1.44 output tokens per second afterward. The first content may
arrive earlier in a `Replace` event, so neither value measures first-token
latency or decode throughput precisely. The model process reached about 0.56 GiB peak
CPU RSS; sampling during the runs observed up to 7.04 GiB of resident GPU GTT.
Other Nim services remained loaded and compilation was active. For context, an
independent llama.cpp Vulkan benchmark reports 48.89 sustained decode tokens
per second for Qwen3-4B Q8 on the same processor; its precision, runtime, and
measurement differ from this run. See
[the published benchmark](https://github.com/matnum/local-llm-benchmarks).

After increasing the Radeon system-memory allocation to 96 GiB of GTT, the
same Qwen3-4B INT4 workload averaged 1.35 output tokens per second including
prefill across five warm runs. Mean prefill including logits readback was
8.12 seconds (about 264 input tokens per second); mean time to first streamed
content was 8.17 seconds, and mean total response time was 94.63 seconds.
The estimated rate after first streamed content was 1.47 output tokens per
second; stream events can contain more than one token. Sampling observed up
to 6.99 GiB of resident GPU GTT, and the process reached 0.57 GiB peak CPU RSS.
Other services and compilation were active during this run. The larger GTT
limit did not materially change this model's throughput; the Q8 llama.cpp
benchmark above uses a different quantization, runtime, and timing method.
After the same restart, two messages in the existing browser test chat completed
in approximately 30 and 26 seconds. The first response was `READY.` and the
follow-up was `DONE.`; streaming and completion events were observed, and the
queues drained without redelivery. These timings include the surrounding
application workflow and are not measurements of isolated model decoding.

With an explicit INT8 override on the same Qwen3-4B checkpoint, prompt, and
128-token output, five warm Vulkan runs averaged 1.96 output tokens per second
including prefill. Mean prefill was 7.10 seconds (about 302 input tokens per
second), mean first streamed content was 7.15 seconds, and mean total time was
65.32 seconds. The estimated post-first-content rate was 2.18 tokens per second;
stream events do not necessarily correspond to individual tokens. Sampling
observed up to 7.74 GiB of resident GPU GTT. Peak process RSS during first-time
conversion and inference was 7.76 GiB. Other services were loaded and two-job
compilations overlapped the trials. Unlike the published Q8 benchmark, this
measurement uses Nim and includes its own prompt and timing choices.

With native SPIR-V on the same Radeon 8060S, the same Qwen3-4B INT4 prompt and
128-token output averaged 1.33 output tokens per second including prompt
processing across five warm runs. Mean time to the first recorded `Append`
event was 9.18 seconds, mean total time was 96.44 seconds, and the estimated
rate after that event was 1.46 tokens per second. Initial content can arrive
earlier in a `Replace` event, and prefill was not timed independently. The
process reached approximately 0.56 GiB peak CPU
RSS, and sampling observed up to 7.00 GiB of resident GPU GTT. The model
revision was `1cfa9a7208912126459214e8b04321603b3df60c`; other Nim services
were running and compilation overlapped some trials. These rates use INT4 and
the Nim streaming timer, whereas the published 48.89 tokens per second is
llama.cpp's Q8 sustained decode measurement with a different workload.

For one fixed MiniLM text input, CPU and native Vulkan produced finite
384-dimensional embeddings at INT4, INT8, FP16, BF16, and FP32. Vulkan cosine
similarities against CPU FP32 were approximately 0.9812, 0.99989, 0.9999995,
0.99998, and 1.0 respectively. Reloading the CPU INT4 cache produced identical
values. These checks do not establish task quality across models or devices.

For the repository's dog image, MobileNet selected golden retriever as its
highest-scoring label at all five precisions on both CPU and native Vulkan.
The GIT FP32 caption changed from "golden retriever puppy on a black background"
to "portrait of a cute puppy on a black" after correcting its image-to-text
attention mask and configured vision activation. Both captions describe that
single image; this is not a broad caption-quality comparison.

For the repository's dog audio, CNN8RNN selected Bark as its highest-scoring
label on native Vulkan at all five precisions. On CPU FP32, correcting the
spectrogram's right-edge reflection changed the Bark score from 0.82595 to
0.82604 and retained the same top five labels. These are single-input checks,
not general audio-quality or all-architecture validation. Quantized output
quality and peak memory depend on the model, checkpoint, and device; measure
both for the intended workload before choosing a precision.
