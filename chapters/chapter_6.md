# Chapter 6: Let the Compiler Do the Work — ARM64 Edition

*Learn Rust the Dangerous Way (ARM64), Part 6*

[Series Overview](../README.md) | Previous: [Chapter 5](chapter_5.md)

---

In this series so far, we've taken a C program and converted it into a faster, smaller, and reasonably robust Rust program targeting ARM64 with NEON. The Rust program is a recognizable descendant of the C program, and that was deliberate.

In this bonus section, we'll walk through how we'd write the program **from scratch** in idiomatic Rust. We'll rely on compiler **auto-vectorization** to produce a program that is shorter, simpler, portable, and significantly faster — without any `unsafe` at all.

Can it be? Read on.

## A Review

Recall from [Chapter 5](chapter_5.md) that we had a mostly-safe Rust program with two kinds of remaining `unsafe` code:

1. **Explicit ARM64 NEON intrinsics** — making us non-portable and architecture-dependent.
2. **Type-punning of memory** between `f64` and `float64x2_t` to support the vector intrinsics.

## Back to Basics: A Simple Idiomatic Version

From the original C program, we inherited a bunch of optimizations. Let's undo them and implement the essential algorithm without making assumptions about the target architecture. Because the algorithm consists of simple loops processing independent array elements, it's an excellent candidate for auto-vectorization.

### Rusty Bits

I'm using standard Rust conventions as implemented by `rustfmt`. The code is authentically how I'd solve this problem — no whizbang features required.

The main pattern you'll see is **iterators**. Iterators in Rust play a similar role to C++ iterators, but the comparison quickly leads you astray. For background, read [the Iterators section of the Rust book](https://doc.rust-lang.org/book/ch13-02-iterators.html).

### Fundamentals

Each body in the simulation:

```rust
#[derive(Clone, Debug)]
struct Body {
    position: [f64; 3],
    velocity: [f64; 3],
    mass: f64,
}
```

I derive `Clone` (explicit copying is okay) and `Debug` (pretty debugging output). This is by habit; neither is strictly required here.

Constants:

```rust
const BODIES_COUNT: usize = 5;
const SOLAR_MASS: f64 = 4. * std::f64::consts::PI * std::f64::consts::PI;
const DAYS_PER_YEAR: f64 = 365.24;

/// Number of unique body-body interactions.
const INTERACTIONS: usize = BODIES_COUNT * (BODIES_COUNT - 1) / 2;
```

The starting state uses Rust's numeric literal underscores for readability (`4.841_431_442` instead of `4.841431442`) and rounds constants to actual `f64` precision:

```rust
const STARTING_STATE: [Body; BODIES_COUNT] = [
    // Sun
    Body {
        mass: SOLAR_MASS,
        position: [0.; 3],
        velocity: [0.; 3],
    },
    // Jupiter
    Body {
        position: [
             4.841_431_442_464_72e0,
            -1.160_320_044_027_428_4e0,
            -1.036_220_444_711_231_1e-1,
        ],
        velocity: [
             1.660_076_642_744_037e-3 * DAYS_PER_YEAR,
             7.699_011_184_197_404e-3 * DAYS_PER_YEAR,
            -6.904_600_169_720_63e-5 * DAYS_PER_YEAR,
        ],
        mass: 9.547_919_384_243_266e-4 * SOLAR_MASS,
    },
    // Saturn
    Body {
        position: [
             8.343_366_718_244_58e0,
             4.124_798_564_124_305e0,
            -4.035_234_171_143_214e-1,
        ],
        velocity: [
            -2.767_425_107_268_624e-3 * DAYS_PER_YEAR,
             4.998_528_012_349_172e-3 * DAYS_PER_YEAR,
             2.304_172_975_737_639_3e-5 * DAYS_PER_YEAR,
        ],
        mass: 2.858_859_806_661_308e-4 * SOLAR_MASS,
    },
    // Uranus
    Body {
        position: [
             1.289_436_956_213_913_1e1,
            -1.511_115_140_169_863_1e1,
            -2.233_075_788_926_557_3e-1,
        ],
        velocity: [
             2.964_601_375_647_616e-3 * DAYS_PER_YEAR,
             2.378_471_739_594_809_5e-3 * DAYS_PER_YEAR,
            -2.965_895_685_402_375_6e-5 * DAYS_PER_YEAR,
        ],
        mass: 4.366_244_043_351_563e-5 * SOLAR_MASS,
    },
    // Neptune
    Body {
        position: [
             1.537_969_711_485_091_1e1,
            -2.591_931_460_998_796_4e1,
             1.792_587_729_503_711_8e-1,
        ],
        velocity: [
             2.680_677_724_903_893_2e-3 * DAYS_PER_YEAR,
             1.628_241_700_382_423e-3 * DAYS_PER_YEAR,
            -9.515_922_545_197_159e-5 * DAYS_PER_YEAR,
        ],
        mass: 5.151_389_020_466_114_5e-5 * SOLAR_MASS,
    },
];
```

### A Handy Utility

I got tired of writing `x * x`, so:

```rust
fn sqr(x: f64) -> f64 { x * x }
```

In C, you might be tempted to use a macro for this:
```c
#define sqr(x) ((x) * (x))
```
But writing a safe C macro where `x` isn't evaluated twice is surprisingly tricky — if `x` has side effects, the macro silently evaluates it twice. A Rust function is simpler, correct, and gets aggressively inlined by the compiler at `opt-level=3` (zero overhead). You'll basically never see a macro used for something like this in Rust code. If you're worried about inlining, you can annotate it:

```rust
#[inline(always)]
fn sqr(x: f64) -> f64 { x * x }
```

But in practice, `rustc` handles this automatically.

### `offset_momentum`

```rust
fn offset_momentum(bodies: &mut [Body; BODIES_COUNT]) {
    let (sun, planets) = bodies.split_first_mut().unwrap();
    sun.velocity = [0.; 3];
    for planet in planets {
        for m in 0..3 {
            sun.velocity[m] -= planet.velocity[m] * planet.mass / SOLAR_MASS;
        }
    }
}
```

This is a slightly different algorithm from the C version — the C loop subtracted each body's velocity from the sun's, including the sun's own velocity, as a complex way of initializing it to zero. The Rust version explicitly zeros first, then iterates only the planets.

The C version is hard to translate directly with iterators because in each iteration:
- `bodies[0]` (the sun) gets **written**.
- `bodies[i]` (which can be the sun or a planet) gets **read**.

On iteration 0, `bodies[0]` and `bodies[i]` are the **same location** — the names alias. Rust has strict rules against simultaneous mutable and shared references to the same data, to prevent data races and [iterator invalidation](https://wiki.c2.com/?IteratorInvalidationProblem) bugs. The borrow checker would reject a naive translation.

The fix is `split_first_mut()`, which splits the array into two **non-overlapping** sections: the sun on one side, the planets on the other. Now we can mutate the sun freely while iterating over the planets, because the two references are provably non-aliasing.

> [!NOTE]
> `split_first_mut()` is itself implemented using `unsafe` code under the hood — it's a safe API wrapping an unsafe operation, exactly like the `Interactions` union accessor we built in Chapter 4. This is a recurring pattern in Rust: `unsafe` is used to implement safe abstractions, not eliminated entirely.

Using iterators also avoids bounds checks by construction: the iterator knows its own bounds, so no runtime checking is needed.

### `output_energy`

```rust
fn output_energy(bodies: &mut [Body; BODIES_COUNT]) {
    let mut energy = 0.;
    for (i, body) in bodies.iter().enumerate() {
        energy += 0.5 * body.mass
            * (sqr(body.velocity[0]) + sqr(body.velocity[1]) + sqr(body.velocity[2]));

        for body2 in &bodies[i + 1..BODIES_COUNT] {
            energy -= body.mass * body2.mass
                / f64::sqrt(
                    sqr(body.position[0] - body2.position[0])
                  + sqr(body.position[1] - body2.position[1])
                  + sqr(body.position[2] - body2.position[2]),
                );
        }
    }
    println!("{:.9}", energy);
}
```

The `bodies.iter().enumerate()` pattern processes all items with their indices — a common Rust idiom that naturally avoids bounds checks. The inner loop uses slice syntax `&bodies[i + 1..]` to iterate over bodies with higher indices.

I strongly prefer `body` and `body2` over `bodies[i]` and `bodies[j]` — they're easier to distinguish in equations.

### `advance`

The hot loop, now expressed as simple, straightforward code:

```rust
fn advance(bodies: &mut [Body; BODIES_COUNT]) {
    // Phase 1: Compute position deltas between each pair
    let mut position_deltas = [[0.; 3]; INTERACTIONS];
    {
        let mut k = 0;
        for i in 0..BODIES_COUNT - 1 {
            for j in i + 1..BODIES_COUNT {
                for (m, pd) in position_deltas[k].iter_mut().enumerate() {
                    *pd = bodies[i].position[m] - bodies[j].position[m];
                }
                k += 1;
            }
        }
    }

    // Phase 2: Compute gravitational magnitudes
    let magnitudes = {
        let mut magnitudes = [0.; INTERACTIONS];
        for (i, mag) in magnitudes.iter_mut().enumerate() {
            let distance_squared =
                sqr(position_deltas[i][0])
              + sqr(position_deltas[i][1])
              + sqr(position_deltas[i][2]);
            *mag = 0.01 / (distance_squared * distance_squared.sqrt());
        }
        magnitudes
    };
```

Notice the **"freeze" pattern** for `magnitudes`: we declare a `mut` binding inside the block, fill it in, then the block expression evaluates to the array, which gets assigned to an *immutable* `let magnitudes`. After this, `magnitudes` can't be accidentally mutated later in the function.

I tried to apply this same pattern to `position_deltas`, but doing so caused the compiler to generate a `memcpy` to move the array out of the block — a compiler bug or missed optimization. This is a great example of why benchmarking matters: two structurally identical patterns can have different performance characteristics due to compiler internals. `position_deltas` stays `mut` as a pragmatic workaround.

    // Phase 3: Apply gravitational forces to velocities
    {
        let mut k = 0;
        for i in 0..BODIES_COUNT - 1 {
            for j in i + 1..BODIES_COUNT {
                let i_mass_mag = bodies[i].mass * magnitudes[k];
                let j_mass_mag = bodies[j].mass * magnitudes[k];
                for (m, pd) in position_deltas[k].iter().enumerate() {
                    bodies[i].velocity[m] -= *pd * j_mass_mag;
                    bodies[j].velocity[m] += *pd * i_mass_mag;
                }
                k += 1;
            }
        }
    }

    // Phase 4: Update positions from velocities
    for body in bodies {
        for (m, pos) in body.position.iter_mut().enumerate() {
            *pos += 0.01 * body.velocity[m];
        }
    }
}
```

Notice what's *missing*: no NEON intrinsics. No `float64x2_t`. No `union`. No `unsafe`. No `#[repr(align(16))]`. Just plain loops over arrays.

Also notice: we used real `sqrt` instead of an approximation. The previous versions used a reciprocal square root estimate with Newton-Raphson refinement for performance. We'll see whether the simplicity costs us.

### `main`

```rust
fn main() {
    let c = std::env::args().nth(1).unwrap().parse().unwrap();
    let mut solar_bodies = STARTING_STATE;
    offset_momentum(&mut solar_bodies);
    output_energy(&mut solar_bodies);
    for _ in 0..c {
        advance(&mut solar_bodies)
    }
    output_energy(&mut solar_bodies);
}
```

Clean, simple, no `unsafe` anywhere.

## Building the Code

Full source code: [`src/nbody-6.rs`](../src/nbody-6.rs)

```bash
$ rustc --edition=2021 \
    -C opt-level=3 -C codegen-units=1 -C target-cpu=native \
    src/nbody-6.rs -o nbody-6
```

> [!TIP]
> On ARM64, setting `-C target-cpu=native` is especially important for auto-vectorization. It tells the compiler exactly which NEON features your processor supports. For Apple Silicon, this enables advanced features; for Cortex-A72 (Raspberry Pi 4), it enables the appropriate subset.

## Inspecting the Results

Let's disassemble and check for NEON instructions:

```bash
$ objdump -d --demangle nbody-6 | grep -E '(fmul|fadd|fsqrt|fmla)' | head -20
```

On ARM64, you'll see instructions like:

```asm
  401cc0:  4e61dc42  fmul    v2.2d, v2.2d, v1.2d
  401cc4:  4e60d461  fadd    v1.2d, v3.2d, v0.2d
  401cc8:  4ef1f862  fsqrt   v2.2d, v3.2d
  401ccc:  4e61cc42  fmla    v2.2d, v2.2d, v1.2d
```

Those are NEON vector instructions operating on `.2d` — pairs of doubles. The `fmul v2.2d, v2.2d, v1.2d` multiplies two doubles at once. Since we didn't ask for vectorization anywhere in our code, **this is auto-vectorization at work**.

> [!IMPORTANT]
> **ARM64 auto-vectorization advantage:** LLVM's auto-vectorizer is particularly effective on ARM64 because:
>
> 1. **NEON is always available** — no need for feature-detection fallback paths.
> 2. **The instruction encoding is clean** — no legacy MMX/SSE confusion like on x86.
> 3. **FMLA (fused multiply-add)** is available, combining `a * b + c` into a single instruction with better precision and throughput.
> 4. **The register file is large** — 32 NEON registers (vs. 16 XMM registers on x86-64), reducing register pressure.

## Performance Evaluation

Let's compare against our hand-optimized versions (benchmarked at 250,000,000 iterations):

- **`nbody-c` (C via GCC 16):** `12.792s` (Baseline)
- **`nbody-c-clang` (C via Clang 18):** `8.769s` (1.46× speedup)
- **`nbody-5` (Mostly-Safe NEON):** `7.510s` (1.70× speedup)
- **`nbody-6` (Rust Auto-Vectorized):** **`7.096s`** (**1.80× speedup** over GCC, **1.24× speedup** over Clang)

The simpler auto-vectorized program is **significantly faster** than the hand-optimized version. We produced the fastest implementation by doing the *least* work.

Why? Several reasons:

1. **The compiler knows more tricks than we do.** LLVM can use fused multiply-add (`FMLA`), instruction scheduling tuned for the specific microarchitecture, and optimal register allocation — things that are tedious to express in intrinsics.

2. **We used real `sqrt` instead of an approximation.** Counter-intuitively, the hardware `FSQRT` instruction on modern ARM64 cores (especially Apple Silicon and Neoverse V2) is fast enough that the reciprocal square root + Newton-Raphson approach isn't actually a win. The approximation approach trades one `FSQRT` for multiple `FMUL`/`FADD`/`FMLA`/`vrsqrtsq` instructions — on modern out-of-order cores, the hardware sqrt can be pipelined and is often faster overall.

3. **Better memory access patterns.** Without the `Interactions` union and type-punning, the compiler has a clearer picture of our data flow and can optimize memory accesses more aggressively.

> [!NOTE]
> On ARM64 specifically, the performance advantage of auto-vectorization over hand-written NEON can be even larger than on x86. This is because ARM64's `FMLA` (fused multiply-add) is aggressively used by the auto-vectorizer but is awkward to express through intrinsics when your algorithm isn't naturally structured as `a * b + c`.

## The Pros and Cons of Auto-Vectorization

### Pro

- **Simpler and clearer.** Expresses the algorithm straightforwardly, readable without knowing any SIMD instruction set.
- **100% safe.** No `unsafe` of any kind — no crashes, no memory safety issues, no security flaws.
- **Fully portable.** No ARM64-specific code! The same program compiles and runs on x86, x86-64, ARM32, ARM64, RISC-V, WASM — everywhere.
- **More accurate.** We used real `sqrt` instead of an approximation.
- **Automatically benefits from new instructions.** Change `-C target-cpu=` to a newer processor and the compiler can use newer features (like SVE on ARM or AVX-512 on x86) without code changes.

### Con

Auto-vectorization is **magic**. When magic doesn't work, it's hard to tell why.

Here's a concrete example of how it can fail. In the original x86 tutorial, targeting AVX (256-bit vectors, processing four doubles at once instead of two) seemed like it should double performance. Instead:

> "When targeting AVX, rustc 1.39.0 fails to vectorize the `sqrt` in the magnitude computation loop. `sqrt` is the most expensive instruction we have, and instead of getting twice as cheap, it got twice as expensive. I was able to detect this with a benchmark, but to diagnose it I had to read the assembly listing — and that got me no closer to explaining why it fails."

On ARM64, we can tell a similar story with SVE (Scalable Vector Extension, available on Neoverse V1/V2, Graviton 3, and some Apple Silicon). SVE promises variable-length vectors that could process 8+ doubles per cycle. But `rustc`'s SVE auto-vectorization is less mature than its NEON auto-vectorization, and for this particular loop structure you may find that enabling SVE (`-C target-feature=+sve`) doesn't improve performance — or even regresses it — depending on the compiler version and microarchitecture.

The lesson in both cases: **benchmark on the target hardware, with the actual compiler version you're using**. Auto-vectorization hiccups are real, and they can show up without warning when you upgrade the compiler or change the target CPU.

Auto-vectorization may also require care in how you write loops. The LLVM docs on [auto-vectorization](https://llvm.org/docs/Vectorizers.html) show patterns to use and avoid.

## Conclusion

We've written a simpler program that runs **much faster** than our hand-optimized code, thanks to the compiler. My personal recommendation: start with auto-vectorization. In my experience, the time spent inspecting auto-vectorization hiccups is far less than the time spent hand-optimizing for a specific processor — and the result is portable.

When you write high-performance code, you're always relying on compiler optimization passes. Auto-vectorization is one such pass. You should have performance regression tests:

- **Pin your compiler version** — Rust's `rust-toolchain` file does this.
- **Include benchmarks** in your CI flow — [Criterion](https://docs.rs/criterion/) is excellent.
- **Re-benchmark on compiler upgrades.**

You don't have to agree with me. Maybe auto-vectorization asks you to put too much trust in the compiler. That's fine! The beautiful thing about Rust is that both approaches — hand-optimized NEON (Chapter 5) and auto-vectorized (this chapter) — are available, and you can measure and choose.

> [!TIP]
> **ARM64 final note:** ARM64 is a particularly good target for auto-vectorization because the architecture was designed from the ground up with clean SIMD semantics (no MMX legacy), a large register file, and mandatory NEON support. The compiler has every advantage it needs to vectorize your code effectively.

---

*This concludes the ARM64 adaptation of "Learn Rust the Dangerous Way." The original tutorial by Cliff L. Biffle is available at [cliffle.com/p/dangerust](https://cliffle.com/p/dangerust/).*
