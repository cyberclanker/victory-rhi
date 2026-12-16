# Optional CPU scheduling on Windows x64

The default build uses the existing Rust scheduling paths. To compile both native
backends, install the MSVC C++ tools with OpenMP support and run these commands
from the repository root.

```powershell
git submodule update --init fastflow
cargo build --locked --release -p victory --features spm --target x86_64-pc-windows-msvc
```

Set `$env:VICTORY_SPM = "fastflow"` or `$env:VICTORY_SPM = "openmp"` before
starting the process. Leave it unset to use the original scheduling policy.
The selection is read once per process. Set `$env:VICTORY_SPM_TRACE = "1"` to
print worker counts and wall time for admitted native batches to stderr.
These timings include waiting for completion and do not measure frame time.

## Scheduling

The scheduler uses available logical processors minus two, clamped to 1 through 8.
This is a budget for participating work. It does not set thread affinity or
limit the number of threads created by the runtime, native libraries or driver.

- DirectStorage, pipeline creation and thin command translation keep their ordered
  queues. Each service reserves up to a quarter of the budget rounded up at startup.
  A service always gets one worker for progress, even if the budget is exhausted.
  General pipeline workers check screen jobs first. A small budget can reduce
  throughput or delay other jobs behind slow pipeline compilations.
- Landing, descriptor and record processing borrow remaining helper slots for
  each batch. The caller continues to process jobs even if no helpers are free.
- Shader CLI batches use at most two workers. Replay pipeline creation and
  staging reads use their existing atomic job cursors. The native backend
  runs a bounded number of consumers instead of spawning threads per batch.
- Large texture reads split disjoint output rows across up to four workers.
  A busy native pool or insufficient capacity falls back to the caller.
  Batches join before returning. GPU submission and fence order stay unchanged.

## Cache and memory

Concurrent misses for the same shader key wait for the first conversion to
publish and then recheck the file. Unrelated keys can convert concurrently.
The active set only tracks conversions in progress.

Each thread can retain one byte buffer of at most 1 MiB across shader cache,
compressed input, zlib and BCPack operations. A nested call owns its own
allocation while the outer buffer is in use. XMA decoding can retain one
stereo frame of scratch samples. Audio timing and ring publication stay on
the existing decoder thread.
