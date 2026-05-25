# Chapter 0: Why Learn Rust the Dangerous Way? — ARM64 Edition

[Series Overview](../README.md)

## Introduction

This is an ARM64 adaptation of Cliff L. Biffle's "Learn Rust the Dangerous Way" tutorial. The original tutorial targets x86-64 with SSE2; this version targets **ARM64 (AArch64) with NEON SIMD** — the architecture powering Apple Silicon, AWS Graviton, Ampere Altra, Raspberry Pi 4/5, and virtually all modern smartphones and tablets.

The core philosophy remains identical: Rust is a great tool for C programmers, but most Rust tutorials start with higher-level concepts and treat `unsafe` code as an afterthought. For low-level systems programmers — the kind who write firmware, game engines, OS kernels, and HPC code — this approach can feel alienating.

In this series, we take a different approach. We start with a grungy, optimized, pointer-punning, SIMD-using, heap-eschewing C program and translate it into Rust. Not into safe, idiomatic Rust — into `unsafe` Rust that does all the same dangerous things the C program did. Then, step by step, we evolve it into safer code, applying Rust's features and studying their advantages at each step.

**The ground rule: no step may lose performance.**

By the end, we'll have a 95%-safe Rust program — immune to crashes, segfaults, and buffer overflows — that is slightly *faster* than the original C program implementing the exact same algorithm.

## Why ARM64?

The original tutorial uses Intel SSE2 intrinsics (`__m128d`, `_mm_add_pd`, etc.) for SIMD vectorization. While SSE2 is universal on x86-64, the computing world has shifted dramatically toward ARM64:

- **Apple Silicon** (M1, M2, M3, M4) — every Mac, iPad, and iPhone
- **Cloud servers** — AWS Graviton, Ampere Altra, Azure Cobalt
- **Embedded/Edge** — Raspberry Pi 4/5, NVIDIA Jetson
- **Mobile** — every Android and iOS device

ARM64's SIMD unit is called **NEON** (also known as Advanced SIMD). Like SSE2, NEON provides 128-bit vector registers that can hold two `f64` values. The concepts translate directly:

| x86 SSE2 Concept | ARM64 NEON Equivalent |
|---|---|
| `__m128d` (2×f64 vector) | `float64x2_t` (2×f64 vector) |
| `_mm_add_pd(a, b)` | `vaddq_f64(a, b)` |
| `_mm_mul_pd(a, b)` | `vmulq_f64(a, b)` |
| `_mm_sub_pd(a, b)` | `vsubq_f64(a, b)` |
| `_mm_div_pd(a, b)` | `vdivq_f64(a, b)` |
| `_mm_set1_pd(x)` | `vdupq_n_f64(x)` |
| `_mm_rsqrt_ps` + `_mm_cvtps/pd` | `vrsqrteq_f64` (native f64) |
| 16-byte alignment | 16-byte alignment (same) |

> [!NOTE]
> One significant advantage of ARM64 NEON over x86 SSE2: NEON provides a **native double-precision reciprocal square root estimate** (`vrsqrteq_f64`) that operates directly on `f64` values. The x86 version (`_mm_rsqrt_ps`) only works on single-precision `f32`, requiring awkward conversion steps (`_mm_cvtpd_ps` / `_mm_cvtps_pd`).

## What This Isn't

This isn't a complete course on Rust — it's meant to complement other resources. Read [the Rust book](https://doc.rust-lang.org/book/) to learn what Rust's features are; read this to put them in context with the low-level ARM64 programming you already understand.

It also isn't a NEON tutorial. If you want to deeply understand ARM NEON, the [ARM Intrinsics Reference](https://developer.arm.com/architectures/instruction-sets/intrinsics/) is your friend.

## Interested?

Head to Chapter 1: [You Can't Write C in Just Any Ol' Language](chapter_1.md).
