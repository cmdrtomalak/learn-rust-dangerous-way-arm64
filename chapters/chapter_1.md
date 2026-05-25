# Chapter 1: You Can't Write C in Just Any Ol' Language — ARM64 Edition

*Learn Rust the Dangerous Way (ARM64), Part 1*

[Series Overview](../README.md) | Next: [Chapter 2](chapter_2.md)

---

In this part, we'll take a grungy optimized C program and translate it, fairly literally, into a grungy optimized unsafe Rust program targeting **ARM64 with NEON SIMD**. It'll get the same results, with the same performance, as the original.

## Our First Program

We need a C program that is:

- Fairly short,
- Self-contained,
- Aggressively optimized using some C tricks,
- But not a complete toy.

We're using a solar system simulator (nbody) from the Benchmarks Game. The original program uses x86 SSE for vectorization. For ARM64, we adapt it to use **NEON** — ARM's Advanced SIMD extension that provides 128-bit vector registers, just like SSE2.

On ARM64 platforms, NEON is **always available** — unlike SSE2 on x86 where it's technically an extension (though universally present on x86-64). Every AArch64 processor implements NEON as a mandatory part of the architecture. This is actually a simplification for us — we won't need to worry about feature detection later in the series.

## Initial Translation to Ugly Rust

Let's work through the C program and write a Rust program that does the same thing on ARM64. We'll need to think carefully about what the C program is expressing — and what changes when we switch from Intel SSE to ARM NEON.

### Prelude

The top of the C file is bookkeeping. We need different imports for ARM64:

C (x86 original):
```c
#include <stdint.h>
#include <stdalign.h>
#include <immintrin.h>   // Intel SSE/AVX intrinsics
#include <math.h>
#include <stdio.h>
```

Rust (ARM64):
```rust
use std::mem;
use std::arch::aarch64::*;   // ARM64 NEON intrinsics
use std::f64::consts::PI;
```

> [!NOTE]
> Where x86 uses `std::arch::x86_64`, ARM64 uses `std::arch::aarch64`. The NEON intrinsics live in this module, providing types like `float64x2_t` (the ARM64 equivalent of `__m128d`).

### Types

The C program defines two types: `intnative_t` (a loop index type, replaced by `usize` in Rust) and `struct body`.

C:
```c
typedef intptr_t intnative_t;

typedef struct {
    double position[3], velocity[3], mass;
} body;
```

Rust:
```rust
// Suppress warnings about C-style naming conventions.
// We'll clean these up in later chapters.
#![allow(
    non_upper_case_globals,
    non_camel_case_types,
    non_snake_case,
)]

#[repr(C)]   // Lay out fields exactly like C would
struct body {
    position: [f64; 3],
    velocity: [f64; 3],
    mass: f64,
}
```

Two notes here:

**Note 1:** The `#![allow(...)]` attribute suppresses Rust's lint warnings about naming conventions. We're keeping C-style names for now so we can compare the two programs side-by-side. We'll clean this up later.

**Note 2:** The `#[repr(C)]` attribute asks Rust to lay out the struct exactly like a C compiler would. Without this, Rust is free to reorder fields for better packing and alignment — something you've probably done by hand before. This program doesn't actually depend on field order, but we'll keep it explicit for now.

### Data

The next section defines constants and the initial state of the solar system. This is where Rust and C are fairly similar, so it's a good place to highlight where they differ.

C:
```c
#define SOLAR_MASS    (4 * M_PI * M_PI)
#define DAYS_PER_YEAR 365.24
#define BODIES_COUNT  5

static body solar_Bodies[] = {
    {   // Sun
        .mass = SOLAR_MASS
    },
    {   // Jupiter
        { 4.84143144246472090e+00,
         -1.16032004402742839e+00,
         -1.03622044471123109e-01 },
        { 1.66007664274403694e-03 * DAYS_PER_YEAR,
          7.69901118419740425e-03 * DAYS_PER_YEAR,
         -6.90460016972063023e-05 * DAYS_PER_YEAR },
        9.54791938424326609e-04 * SOLAR_MASS
    },
    // ... more planets ...
};
```

Rust:
```rust
const SOLAR_MASS: f64 = 4. * PI * PI;           // Note 1
const DAYS_PER_YEAR: f64 = 365.24;
const BODIES_COUNT: usize = 5;

//  ,-------------------------------------- Note 2
//  |       ,---------- Note 3
//  v       v
static mut solar_Bodies: [body; BODIES_COUNT] = [
    body {                                        // Note 4
        // Sun
        mass: SOLAR_MASS,
        position: [0.; 3],                        // Note 5
        velocity: [0.; 3],
    },
    body {
        // Jupiter
        position: [                               // Note 6
            4.84143144246472090e+00,
           -1.16032004402742839e+00,
           -1.03622044471123109e-01,
        ],
        velocity: [
            1.66007664274403694e-03 * DAYS_PER_YEAR,
            7.69901118419740425e-03 * DAYS_PER_YEAR,
           -6.90460016972063023e-05 * DAYS_PER_YEAR,
        ],
        mass: 9.54791938424326609e-04 * SOLAR_MASS,
    },
    // ... more planets here ...
];
```

**Note 1:** C's `#define` macros become typed `const` declarations in Rust. Constants have types, which prevents embarrassing mistakes.

**Note 2:** In C, data is mutable by default unless marked `const`. Rust takes the opposite approach: data is immutable unless marked `mut`. Since we'll be modifying the solar system state during simulation, we need `static mut`.

**Note 3:** C uses an implied array size. Rust requires us to state it explicitly. Since the program would break if this size deviated from `BODIES_COUNT`, this is actually a safety improvement.

**Note 4:** Struct literals in C use naked curly braces `{ ... }`, with the type inferred from context. In Rust, you must state the type: `body { ... }`.

**Note 5:** In C, you can leave struct fields out of a literal (they default to zero). In Rust, you must provide a value for every field. `[0.; 3]` is shorthand for "an array of three `f64` zeros."

**Note 6:** In C (post-C99), you can optionally name fields in a struct literal. In Rust, you must always name them. This means struct literals don't change meaning if you reorder the struct's fields.

### Our First Function: `offset_Momentum`

Let's start with the shortest function. For a short function, it produces a lot of commentary.

C:
```c
static void offset_Momentum(body bodies[]) {
    for (intnative_t i = 0; i < BODIES_COUNT; ++i)
        for (intnative_t m = 0; m < 3; ++m)
            bodies[0].velocity[m] -=
                bodies[i].velocity[m] * bodies[i].mass / SOLAR_MASS;
}
```

Rust:
```rust
//   v------------------------------------- Note 1
unsafe fn offset_Momentum(bodies: *mut body) {
    //                             ^--- Note 2
    for i in 0..BODIES_COUNT {                   // Note 3
        for m in 0..3 {
            (*bodies.add(0)).velocity[m] -=      // Note 4
                (*bodies.add(i)).velocity[m]     // Note 5
                * (*bodies.add(i)).mass / SOLAR_MASS;
        }
    }
}
```

**Note 1:** The function is marked `unsafe`. This simply means we're opting into the ability to do arbitrary (and possibly dumb) things with pointers, and that callers risk corruption if they pass bogus arguments. Same deal the C version offered.

**Note 2:** The C parameter `body bodies[]` looks like an array but is really just a pointer (due to array decay). As it's non-const, the Rust equivalent is `*mut body`.

**Note 3:** A C `for` loop that walks an index through a range becomes a loop over a range in Rust: `0..BODIES_COUNT`. Same generated code, but easier to read because there's no room for "clever" index manipulation.

**Note 4:** Why did `bodies[0]` become `*bodies.add(0)`? Because in this code:
1. We're using raw (C-style) pointers,
2. We're doing arithmetic on them (indexing),
3. We're not checking bounds or NULL.

Rust won't stop us from doing this, but it won't make it *easy* either. Rust nudges you toward safe options by making dangerous options require more typing. We'll clean this up in Chapter 2.

**Note 5:** You might notice `velocity[m]` still uses square brackets. That's because `velocity` is a fixed 3-element array within the struct, and our indices are `0..3`, so every access is in bounds. The compiler can prove this and eliminates the bounds check entirely.

### Second: `output_Energy`

This function applies the same techniques as `offset_Momentum`. I'll highlight only the new concepts.

C:
```c
static void output_Energy(body bodies[]) {
    double energy = 0;
    for (intnative_t i = 0; i < BODIES_COUNT; ++i) {
        energy += 0.5 * bodies[i].mass * (
            bodies[i].velocity[0] * bodies[i].velocity[0] +
            bodies[i].velocity[1] * bodies[i].velocity[1] +
            bodies[i].velocity[2] * bodies[i].velocity[2]);

        for (intnative_t j = i+1; j < BODIES_COUNT; ++j) {
            double position_Delta[3];
            for (intnative_t m = 0; m < 3; ++m)
                position_Delta[m] =
                    bodies[i].position[m] - bodies[j].position[m];

            energy -= bodies[i].mass * bodies[j].mass / sqrt(
                position_Delta[0] * position_Delta[0] +
                position_Delta[1] * position_Delta[1] +
                position_Delta[2] * position_Delta[2]);
        }
    }
    printf("%.9f\n", energy);
}
```

Rust:
```rust
unsafe fn output_Energy(bodies: *mut body) {
    let mut energy = 0.;
    for i in 0..BODIES_COUNT {
        energy += 0.5 * (*bodies.add(i)).mass * (
            (*bodies.add(i)).velocity[0] * (*bodies.add(i)).velocity[0]
          + (*bodies.add(i)).velocity[1] * (*bodies.add(i)).velocity[1]
          + (*bodies.add(i)).velocity[2] * (*bodies.add(i)).velocity[2]);

        for j in i+1..BODIES_COUNT {
            // Note 1: Uninitialized array
            let mut position_Delta =
                [mem::MaybeUninit::<f64>::uninit(); 3];
            for m in 0..3 {
                position_Delta[m].as_mut_ptr().write(
                    (*bodies.add(i)).position[m]
                  - (*bodies.add(j)).position[m]
                );
            }
            // Note 2: Transmute to initialized type
            let position_Delta: [f64; 3] =
                mem::transmute(position_Delta);

            energy -= (*bodies.add(i)).mass
                    * (*bodies.add(j)).mass
                    / f64::sqrt(   // Note 3
                        position_Delta[0] * position_Delta[0]
                      + position_Delta[1] * position_Delta[1]
                      + position_Delta[2] * position_Delta[2]
                    );
        }
    }
    println!("{:.9}", energy);
}
```

**Note 1: Uninitialized memory.** The C declaration `double position_Delta[3];` creates an uninitialized array — the elements contain arbitrary values until the following loop fills them in. In Rust, you have to be explicit about uninitialized memory using `MaybeUninit`. This is deliberately verbose: uninitialized variables are a source of serious bugs, and Rust wants you to think twice.

**Note 2: `transmute`.** `std::mem::transmute` reinterprets the bits of one type as another without any conversion. Here we're shedding the `MaybeUninit` wrapper after we've convinced ourselves the array is fully initialized. As long as the initialization is correct, this `transmute` is safe.

> [!NOTE]
> The `::<f64>` syntax in `MaybeUninit::<f64>::uninit()` is called a **"turbofish"** — it's Rust's syntax for specifying generic type parameters when the compiler can't infer them. This is the only place we need it in this tutorial. The pattern of declaring a new `position_Delta` variable on the left with the same name (shadowing the old one) to change its type is a common Rust idiom — it's not a second variable, it consumes and replaces the original.

**Note 3:** Where C has `sqrt` and `sqrtf`, Rust has `f64::sqrt` and `f32::sqrt`. Explicit, typed, no surprises.

### Third: `advance`

`advance` is the actual simulation — it steps the solar system forward by a tiny amount. This is where the SIMD code lives, and it's where ARM64 NEON diverges most from the x86 SSE2 original.

> [!NOTE]
> **ARM64 NEON naming conventions:** Before diving in, here's a quick primer on NEON intrinsic naming for readers coming from x86. ARM64 NEON operations follow a `v<op>q_<type>` pattern:
> - The `v` prefix marks a NEON (vector) operation.
> - The `q` suffix means "quadword" — 128-bit wide (two doubles, or four floats, etc.).
> - The `_f64` suffix means the elements are `f64` (double-precision).
> - So `vaddq_f64(a, b)` adds two `float64x2_t` vectors element-wise.
> - `vdupq_n_f64(x)` **dup**licates scalar `x` into both lanes — the equivalent of `_mm_set1_pd(x)`.
> - `vrsqrteq_f64(x)` computes an approximate **r**eciprocal **sq**ua**r**e root **e**stimate.
> - `vrsqrtsq_f64(a, b)` computes one Newton-Raphson **r**efinement **s**tep for reciprocal square root.

Let's start with the data declarations at the top:

C (x86 original):
```c
static void advance(body bodies[]) {
    #define INTERACTIONS_COUNT      (BODIES_COUNT*(BODIES_COUNT-1)/2)
    #define ROUNDED_INTERACTIONS_COUNT \
        (INTERACTIONS_COUNT + INTERACTIONS_COUNT%2)

    //  ,--------------------------------- C Note 1: static local
    //  v       v------------------------- C Note 2: alignment
    static alignas(__m128d) double
        position_Deltas[3][ROUNDED_INTERACTIONS_COUNT],
        magnitudes[ROUNDED_INTERACTIONS_COUNT];
```

**C Note 1 — `static` local variables:** A variable inside a function with a `static` qualifier has local *scope* but global *storage* — a single copy is placed in global memory, not the stack. This has important implications:
1. A `static` variable without an initializer is zero-initialized (unlike a regular local, which is uninitialized).
2. It is zeroed only **once**, so this function doesn't pay to re-initialize it on every call — the same performance win as using uninitialized memory.
3. Because it's initialized once, it's only reliably zero the *first* time the function is called. Subsequent calls will find leftover data from previous invocations.
4. As a side effect, the function is **not reentrant** and **not thread-safe** — multiple concurrent invocations would corrupt each other's data.

**C Note 2 — `alignas` specifier:** The `alignas(__m128d)` specifier, new in C11, overrides the natural alignment of the variable. Note carefully: it applies to the **array being declared**, not to a single double. So we have a normal array of doubles, but aligned to a 16-byte boundary — the alignment required by `__m128d` (and ARM64's `float64x2_t`). The reason: we'll later reinterpret these arrays as SIMD vectors, and unaligned SIMD loads are either undefined behavior or a performance hazard.

As the original author noted, using a `union` is actually simpler and less error-prone than `alignas` for this purpose — which is exactly what we do in Chapter 4.

Rust (ARM64):
```rust
unsafe fn advance(bodies: *mut body) {
    const INTERACTIONS_COUNT: usize =
        BODIES_COUNT * (BODIES_COUNT - 1) / 2;
    const ROUNDED_INTERACTIONS_COUNT: usize =
        INTERACTIONS_COUNT + INTERACTIONS_COUNT % 2;

    // Rust Note 1: Alignment wrapper for NEON vectors
    #[repr(align(16))]
    #[derive(Copy, Clone)]
    struct Align16([f64; ROUNDED_INTERACTIONS_COUNT]);

    // Rust Note 2: Static mutable arrays (same trick as C)
    static mut position_Deltas: [Align16; 3] =
        [Align16([0.; ROUNDED_INTERACTIONS_COUNT]); 3];
    static mut magnitudes: Align16 =
        Align16([0.; ROUNDED_INTERACTIONS_COUNT]);
```

**Rust Note 1:** Rust's alignment attribute can only be applied to *types*, not values. So we create an `Align16` wrapper struct — a **tuple struct** with a single unnamed field: `Align16([f64; N])`. The `#[repr(align(16))]` attribute aligns the whole struct to 16 bytes. The `#[derive(Copy, Clone)]` is boilerplate that lets us use this type in array initializers. When we later write `position_Deltas[m].0[k]`, the `.0` accesses that first (and only) unnamed field.

**Rust Note 2:** `static mut` has all the same implications as C `static`: single copy, zero-initialized once, non-reentrant, non-thread-safe. Rust really doesn't like this — it requires `unsafe` to access `static mut` precisely because it can cause data races. We accept this for now because we know this program is single-threaded. We'll fix it in Chapter 5.

The position delta computation loop is identical to x86 — no SIMD is involved here:

```rust
    {
        let mut k = 0;
        for i in 0..BODIES_COUNT - 1 {
            for j in i + 1..BODIES_COUNT {
                for m in 0..3 {
                    position_Deltas[m].0[k] =
                        (*bodies.add(i)).position[m]
                      - (*bodies.add(j)).position[m];
                }
                k += 1;
            }
        }
    }
```

A few notes on the Rust translation of this loop:

- **The `k` variable:** The original C loop uses `for(i=0, k=0; ...)` — declaring two loop variables in a single `for` statement. Rust's `for` loop only supports iterating over a range or iterator, not a general three-clause form. So we decompose this into a separate `let mut k = 0` with explicit incrementing. The outer curly braces `{ ... }` limit `k`'s scope to just this block.

- **The `.0` syntax:** `position_Deltas[m].0[k]` accesses the first (unnamed) field of the `Align16` tuple struct. If you haven't seen tuple struct field access before: `struct Align16([f64; N])` has one field, numbered `.0` (not `.field_name`). This is standard Rust syntax for tuple structs.

- **Rust requires `{}`:** Every loop body requires curly braces in Rust, unlike C where single-statement bodies can omit them.

Now comes the NEON-specific SIMD code — the heart of the performance optimization. This is where ARM64 diverges from x86:

C (x86 SSE2):
```c
for (intnative_t i = 0; i < ROUNDED_INTERACTIONS_COUNT/2; ++i) {
    __m128d position_Delta[3];
    for (intnative_t m = 0; m < 3; ++m)
        position_Delta[m] = ((__m128d *)position_Deltas[m])[i];

    const __m128d distance_Squared =
        position_Delta[0] * position_Delta[0] +
        position_Delta[1] * position_Delta[1] +
        position_Delta[2] * position_Delta[2];

    __m128d distance_Reciprocal =
        _mm_cvtps_pd(_mm_rsqrt_ps(_mm_cvtpd_ps(distance_Squared)));

    for (intnative_t j = 0; j < 2; ++j)
        distance_Reciprocal = distance_Reciprocal * 1.5 -
            0.5 * distance_Squared * distance_Reciprocal *
            (distance_Reciprocal * distance_Reciprocal);

    ((__m128d *)magnitudes)[i] =
        0.01 / distance_Squared * distance_Reciprocal;
}
```

Rust (ARM64 NEON):
```rust
    for i in 0..ROUNDED_INTERACTIONS_COUNT / 2 {
        let mut position_Delta =
            [mem::MaybeUninit::<float64x2_t>::uninit(); 3];
        for m in 0..3 {
            position_Delta[m].as_mut_ptr().write(
                *(&position_Deltas[m].0 as *const f64
                    as *const float64x2_t).add(i)     // Note 1
            );
        }
        let position_Delta: [float64x2_t; 3] =
            mem::transmute(position_Delta);

        // Compute distance² = Δx² + Δy² + Δz²
        let distance_Squared: float64x2_t = vaddq_f64(  // Note 2
            vaddq_f64(
                vmulq_f64(position_Delta[0], position_Delta[0]),
                vmulq_f64(position_Delta[1], position_Delta[1]),
            ),
            vmulq_f64(position_Delta[2], position_Delta[2]),
        );

        // Approximate reciprocal square root (Note 3)
        let mut distance_Reciprocal: float64x2_t =
            vrsqrteq_f64(distance_Squared);

        // Two Newton-Raphson refinement iterations (Note 4)
        for _ in 0..2 {
            distance_Reciprocal = vmulq_f64(
                distance_Reciprocal,
                vrsqrtsq_f64(
                    vmulq_f64(distance_Squared, distance_Reciprocal),
                    distance_Reciprocal,
                ),
            );
        }

        // Store magnitude = 0.01 / distance² × (1/distance)
        (magnitudes.0.as_mut_ptr() as *mut float64x2_t)
            .add(i)
            .write(vmulq_f64(
                vdivq_f64(
                    vdupq_n_f64(0.01),       // Note 5
                    distance_Squared,
                ),
                distance_Reciprocal,
            ));
    }
```

> [!IMPORTANT]
> **The key ARM64 NEON differences from x86 SSE2 in this code:**

**Note 1:** The pointer-casting pattern is identical to x86 — we're reinterpreting `f64` arrays as `float64x2_t` arrays (ARM64's version of `__m128d`). Both are 128-bit, 16-byte-aligned types containing two doubles.

**Note 2:** Where the C code used operator overloading on `__m128d` (e.g., `a * b + c`), we must call NEON intrinsics explicitly. The naming convention is different:

| Operation | x86 SSE2 | ARM64 NEON |
|-----------|----------|------------|
| Add | `_mm_add_pd(a, b)` | `vaddq_f64(a, b)` |
| Multiply | `_mm_mul_pd(a, b)` | `vmulq_f64(a, b)` |
| Subtract | `_mm_sub_pd(a, b)` | `vsubq_f64(a, b)` |
| Divide | `_mm_div_pd(a, b)` | `vdivq_f64(a, b)` |
| Broadcast | `_mm_set1_pd(x)` | `vdupq_n_f64(x)` |

The `q` suffix means "quadword" (128-bit), and `f64` specifies the element type.

**Note 3: Reciprocal square root — a major ARM64 advantage.** The x86 version has to do an awkward dance:
```c
// x86: convert f64→f32, approximate rsqrt, convert f32→f64
_mm_cvtps_pd(_mm_rsqrt_ps(_mm_cvtpd_ps(distance_Squared)))
```
This is because x86's `_mm_rsqrt_ps` only works on single-precision floats. ARM64 NEON has `vrsqrteq_f64` which works **directly on double-precision** — no conversion needed. This is simpler and potentially more accurate.

**Note 4: Newton-Raphson refinement — also cleaner on ARM64.** ARM64 NEON provides a dedicated instruction `vrsqrtsq_f64` that computes one Newton-Raphson refinement step for reciprocal square root. On x86, this refinement had to be expressed manually:
```c
// x86: manual Newton-Raphson
distance_Reciprocal = distance_Reciprocal * 1.5 -
    0.5 * distance_Squared * distance_Reciprocal *
    (distance_Reciprocal * distance_Reciprocal);
```
The ARM64 version is more concise:
```rust
// ARM64: dedicated refinement instruction
distance_Reciprocal = vmulq_f64(
    distance_Reciprocal,
    vrsqrtsq_f64(
        vmulq_f64(distance_Squared, distance_Reciprocal),
        distance_Reciprocal,
    ),
);
```
The `vrsqrtsq_f64(a, b)` intrinsic computes `(3 - a * b) / 2`, which is exactly the refinement factor needed.

**Note 5:** `vdupq_n_f64(0.01)` broadcasts a scalar to both lanes of a NEON vector — the ARM64 equivalent of `_mm_set1_pd(0.01)`.

The rest of `advance` applies velocities and updates positions — no SIMD, so it's identical to the x86 version:

```rust
    // Apply gravitational forces to velocities
    {
        let mut k = 0;
        for i in 0..BODIES_COUNT - 1 {
            for j in i + 1..BODIES_COUNT {
                let i_mass_magnitude =
                    (*bodies.add(i)).mass * magnitudes.0[k];
                let j_mass_magnitude =
                    (*bodies.add(j)).mass * magnitudes.0[k];
                for m in 0..3 {
                    (*bodies.add(i)).velocity[m] -=
                        position_Deltas[m].0[k] * j_mass_magnitude;
                    (*bodies.add(j)).velocity[m] +=
                        position_Deltas[m].0[k] * i_mass_magnitude;
                }
                k += 1;
            }
        }
    }

    // Update positions from velocities
    for i in 0..BODIES_COUNT {
        for m in 0..3 {
            (*bodies.add(i)).position[m] +=
                0.01 * (*bodies.add(i)).velocity[m];
        }
    }
} // end of advance
```

### Finally: `main`

C:
```c
int main(int argc, char *argv[]) {
    offset_Momentum(solar_Bodies);
    output_Energy(solar_Bodies);
    for (intnative_t n = atoi(argv[1]); n--; advance(solar_Bodies));
    output_Energy(solar_Bodies);
}
```

Rust:
```rust
fn main() {
    unsafe {
        offset_Momentum(solar_Bodies.as_mut_ptr());  // Note 1
        output_Energy(solar_Bodies.as_mut_ptr());

        let c = std::env::args()
            .nth(1).unwrap()    // Note 2
            .parse().unwrap();
        for _ in 0..c {
            advance(solar_Bodies.as_mut_ptr())
        }
        output_Energy(solar_Bodies.as_mut_ptr());
    }
}
```

**Note 1:** In C, passing an array name causes "array decay" to a pointer. Rust doesn't do this implicitly — we use `.as_mut_ptr()` to get a mutable pointer to the first element.

**Note 2:** Both programs parse the first command-line argument as an integer. The C version uses `atoi(argv[1])`, which segfaults if no argument is provided. The Rust version uses `.unwrap()` which panics with a clear error message instead.

## Evaluating the Translated Program

Full source code: [`src/nbody-1.rs`](../src/nbody-1.rs)

To build the ARM64 Rust version:

```bash
$ rustc -C opt-level=3 -C target-cpu=native -C codegen-units=1 \
    src/nbody-1.rs -o nbody-1
```

And the C version:
```bash
# Compiling with GCC:
$ gcc -O3 -march=native -funroll-loops -o nbody-c-gcc src/nbody.c -lm

# Compiling with Clang:
$ clang -O3 -march=native -funroll-loops -o nbody-c-clang src/nbody.c -lm
```

Running these (for 250,000,000 iterations) yields:

- **`nbody-c-gcc` (C via GCC 16):** `12.792s`
- **`nbody-c-clang` (C via Clang 18):** `8.769s`
- **`nbody-1` (Rust Phase 1):** `8.945s`

### The Compiler Difference

The Rust translation (`8.945s`) matches the execution speed of the C program compiled with Clang (`8.769s`) within typical measurement noise. However, both Clang and Rust outperform the GCC-compiled version by **45%** (running in 8.7-8.9 seconds vs GCC's 12.8 seconds).

Why this massive gap? It comes down to the backend optimizer. Both `rustc` and `clang` use the LLVM backend. On ARM64 (AArch64), LLVM is highly optimized for instruction scheduling, loop unrolling, and register allocation when dealing with NEON vector registers. LLVM schedules the load operations and vector multiplications in a way that minimizes CPU pipeline bubbles. GCC, on the other hand, compiles the same NEON intrinsics to a sub-optimal instruction layout that stalls the execution pipeline.

This shows that when comparing Rust and C on ARM64, the choice of compiler backend is often more critical than the language itself.

## Next Steps

We've taken a C program and produced an essentially equivalent Rust program for ARM64, right down to the pointer casting and uninitialized variables. The result is a program that neither a Rust nor a C programmer would love, but it makes an important point: we can express the same tricky stuff in Rust that we can in C, just with different syntax.

In [Chapter 2](chapter_2.md), I'll begin cleaning up the code and discuss the advantages of using safe Rust's features to produce more robust code — without losing performance.
