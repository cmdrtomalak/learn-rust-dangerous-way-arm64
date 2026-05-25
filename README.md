# Learn Rust the Dangerous Way — ARM64 Edition

This is an ARM64 (AArch64/NEON) adaptation of Cliff L. Biffle's excellent tutorial
series **"Learn Rust the Dangerous Way"** ([original](https://cliffle.com/p/dangerust/)).

The original tutorial uses an x86-64 N-body solar system simulator with SSE2 SIMD
intrinsics. This adaptation translates all architecture-specific code, prose, and
examples to target **ARM64 with NEON** SIMD — the instruction set used by Apple
Silicon (M1/M2/M3/M4), AWS Graviton, Ampere Altra, Raspberry Pi 4/5, and most
modern smartphones.

## Chapter Index

| # | Chapter | Description |
|---|---------|-------------|
| 0 | [Why Learn Rust the Dangerous Way?](chapters/chapter_0.md) | Introduction and ground rules |
| 1 | [You Can't Write C in Just Any Ol' Language](chapters/chapter_1.md) | Translating optimized C into unsafe Rust for ARM64 |
| 2 | [References Available Upon Request](chapters/chapter_2.md) | How Rust references differ from pointers |
| 3 | [Measure What You Optimize](chapters/chapter_3.md) | Examining uninitialized memory optimizations |
| 4 | [A More Perfect Union](chapters/chapter_4.md) | Safe wrappers for unsafe operations |
| 5 | [Making Safe Things from Unsafe Parts](chapters/chapter_5.md) | Converting to mostly-safe code |
| 6 | [Let the Compiler Do the Work](chapters/chapter_6.md) | Idiomatic Rust with auto-vectorization |

## Performance Benchmarks

Detailed performance findings, compiler comparisons (GCC vs Clang), and phase-by-phase analyses are available in the [Performance & Benchmarking Report](benchmark_report.md).

### Summary Results (250,000,000 Iterations)
- **C (GCC 16):** `12.792s` (Baseline)
- **C (Clang 18):** `8.769s` (1.46× speedup over GCC)
- **Rust Phase 1 (Direct NEON):** `8.945s` (1.43× speedup)
- **Rust Phase 5 (Mostly Safe / Locals):** `7.510s` (1.70× speedup)
- **Rust Phase 6 (Idiomatic / Auto-Vectorized):** **`7.096s`** (**1.80× speedup**)

*Key Takeaway:* The idiomatic, zero-unsafe Rust version utilizing compiler auto-vectorization is the fastest implementation of all, running 1.80× faster than hand-written NEON compiled with GCC, and 1.24× faster than hand-written NEON compiled with Clang. Stack-allocated locals also outperform static mut memory on ARM64.

#### Why is Clang so much faster than GCC here?
Both Clang and Rust use the **LLVM backend optimizer**. On ARM64 (AArch64), LLVM features highly tuned instruction scheduling, loop unrolling, and register allocation specifically optimized for NEON vector units. LLVM is able to group load operations and vector multiplications in a way that minimizes CPU pipeline bubbles/stalls and maximizes execution throughput. GCC, on the other hand, compiles identical NEON intrinsics to a less optimal instruction sequence that regularly stalls the execution pipeline on modern AArch64 cores. This demonstrates that when targeting ARM64, the choice of compiler backend can be far more critical than the language itself.

## Source Code

Each chapter's corresponding Rust source file is in the `src/` directory:

| File | Description |
|------|-------------|
| [`src/nbody-1.rs`](src/nbody-1.rs) | Phase 1: Direct unsafe translation with NEON |
| [`src/nbody-2.rs`](src/nbody-2.rs) | Phase 2: References instead of pointers |
| [`src/nbody-3.rs`](src/nbody-3.rs) | Phase 3: Removing unnecessary uninitialized memory |
| [`src/nbody-4.rs`](src/nbody-4.rs) | Phase 4: Union-based type punning |
| [`src/nbody-5.rs`](src/nbody-5.rs) | Phase 5: Mostly-safe code |
| [`src/nbody-6.rs`](src/nbody-6.rs) | Phase 6: Idiomatic Rust, no unsafe |

## Building & Running

A `Makefile` is provided to automate compilation and benchmarking of all C and Rust versions.

### 1. Compile All Examples
To compile both C versions (using `gcc` and `clang`) and all six Rust phases:
```bash
make
```

### 2. Verify Output & Correctness
Run all implementations with 1,000 iterations to check that they produce identical solar system energies:
```bash
make run-all
```
*(Expected output for all versions starts at `-0.169075164` and ends at `-0.169087605`.)*

### 3. Run Benchmarks
To compare the performance of each stage yourself using `hyperfine` (runs 50,000,000 iterations):
```bash
# If not installed: cargo install hyperfine
make benchmark
```

### 4. Direct Manual Compilation
If you prefer compiling individual files manually:
- **Rust Example:**
  ```bash
  rustc -C opt-level=3 -C target-cpu=native -C codegen-units=1 src/nbody-1.rs -o nbody-1
  ```
- **C Version (GCC):**
  ```bash
  gcc -O3 -march=native -funroll-loops src/nbody.c -o nbody-c-gcc -lm
  ```
- **C Version (Clang):**
  ```bash
  clang -O3 -march=native -funroll-loops src/nbody.c -o nbody-c-clang -lm
  ```

### 5. Running Manually
Run any compiled binary followed by the iteration count (e.g., 50M iterations):
```bash
./nbody-1 50000000
./nbody-c-clang 50000000
```

### 6. Cleanup
To remove all compiled binaries:
```bash
make clean
```

| Aspect | x86 Original | ARM64 Adaptation |
|--------|-------------|-----------------|
| SIMD type | `__m128d` (2×f64) | `float64x2_t` (2×f64) |
| SIMD module | `std::arch::x86_64` | `std::arch::aarch64` |
| Intrinsic prefix | `_mm_*` | `v*q_f64` |
| Alignment | `#[repr(align(16))]` | `#[repr(align(16))]` (same) |
| Feature gate | `target_feature = "sse2"` | `target_feature = "neon"` |
| Reciprocal sqrt | `_mm_rsqrt_ps` (approx) | `vrsqrteq_f64` (approx) |

## Credits

- **Original tutorial**: [Learn Rust the Dangerous Way](https://cliffle.com/p/dangerust/) by Cliff L. Biffle
- **Original benchmark program**: [nbody from the Benchmarks Game](https://benchmarksgame-team.pages.debian.net/benchmarksgame/)
- **ARM64 adaptation**: Generated for educational purposes
