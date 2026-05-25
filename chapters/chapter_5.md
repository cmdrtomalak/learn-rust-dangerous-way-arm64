# Chapter 5: Making Safe Things from Unsafe Parts — ARM64 Edition

*Learn Rust the Dangerous Way (ARM64), Part 5*

[Series Overview](../README.md) | Previous: [Chapter 4](chapter_4.md) | Next: [Chapter 6](chapter_6.md)

---

In [Chapter 4](chapter_4.md) we corralled the type-punning `unsafe` code into a clean `union`-based API. In this chapter, we'll tackle the remaining reasons why `advance` is an `unsafe fn`, and make it safe — not by removing all the `unsafe`, but by narrowing it down to small, inspectable blocks.

This is a dense chapter. Refill your coffee.

## The State of `advance`

At the end of Chapter 4, our program was: [`src/nbody-4.rs`](../src/nbody-4.rs)

Like in the original C program, `advance` is long (~149 lines). It's still marked `unsafe fn`. If you were to remove the `unsafe` modifier and try to compile, you'd get a bunch of errors. These fall into two categories:

### Mutable Statics

`advance` contains two `static mut` variables:

```rust
static mut position_Deltas: [Interactions; 3] =
    [Interactions { scalars: [0.; ROUNDED_INTERACTIONS_COUNT] }; 3];
static mut magnitudes: Interactions =
    Interactions { scalars: [0.; ROUNDED_INTERACTIONS_COUNT] };
```

These are used like locals within `advance`, but stored in global memory. Why? Performance — these arrays aren't tiny (each `Interactions` contains 10 `f64`s, so `position_Deltas` holds 30 — that's 240 bytes). If declared as locals, the function would need to allocate a large stack frame and initialize it on each call. `advance` is called millions of times, and that cost adds up. Experimentally, the naive approach of switching `static` to `let` costs about **5%** on ARM64.

The `static mut` makes the function non-reentrant and non-thread-safe. Rust really doesn't like this because Rust guarantees no data races. But we're not writing safe Rust yet, so we handle thread safety ourselves — by not having threads.

### SIMD Intrinsics

All the NEON intrinsics in the standard library are `unsafe`.

This might seem unnecessary — `vaddq_f64` just adds numbers without touching memory. So why `unsafe`?

On ARM64, the situation is actually better than on x86. **NEON is mandatory on all AArch64 processors** — there is no AArch64 chip without NEON support. Unlike x86 where SSE2 is technically an extension (though universally present on x86-64), ARM64 made NEON a required part of the architecture specification.

Despite this architectural guarantee, Rust's standard library still marks NEON intrinsics as `unsafe`. This is because Rust's safety story for SIMD intrinsics is applied uniformly across all architectures. Some NEON extensions (like SVE, SVE2, or SME) *are* optional, and the infrastructure applies equally.

> [!NOTE]
> **ARM64 advantage for safety:** Because NEON is mandatory on AArch64, the `#[cfg(target_feature = "neon")]` guard we'll add later is *always* true when targeting `aarch64`. This means our safety guarantee is effectively free — unlike on x86 where targeting a very old processor could theoretically lack SSE2.

## Getting to Safety

### Getting the Static Out

The key observation: `advance` overwrites the working arrays every time it's called. Data from previous invocations doesn't get used — it just sits there as a side effect. So instead of storing them in `static mut`, we can allocate them in the *caller* and pass them by reference.

The signature changes:

```rust
// Before:
unsafe fn advance(bodies: &mut [body; BODIES_COUNT]) { ... }

// After:
unsafe fn advance(
    bodies: &mut [body; BODIES_COUNT],
    position_Deltas: &mut [Interactions; 3],    // New!
    magnitudes: &mut Interactions,               // New!
) { ... }
```

And `main` allocates them:

```rust
fn main() {
    let mut position_Deltas: [Interactions; 3] =
        [Interactions { scalars: [0.; ROUNDED_INTERACTIONS_COUNT] }; 3];
    let mut magnitudes: Interactions =
        Interactions { scalars: [0.; ROUNDED_INTERACTIONS_COUNT] };

    unsafe {
        offset_Momentum(&mut solar_Bodies);
        output_Energy(&mut solar_Bodies);
        let c = std::env::args().nth(1).unwrap().parse().unwrap();
        for _ in 0..c {
            advance(
                &mut solar_Bodies,
                &mut position_Deltas,
                &mut magnitudes,
            )
        }
        output_Energy(&mut solar_Bodies);
    }
}
```

Since `main` allocates these arrays once and passes them to every call of `advance`, they stay alive across all iterations without being re-initialized. Same optimization, no global mutable state.

> [!NOTE]
> **x86 vs. ARM64 Architectural Difference: Globals vs. Stack Locals**
>
> In the original x86-64 tutorial, the author noted that allocating working arrays on the stack (`let`) rather than in global static memory (`static mut`) caused a **0.3% to 0.8% performance penalty**. This is because on x86-64, global memory locations can sometimes be referenced via absolute addressing offsets embedded in the instruction stream or RIP-relative addressing that is highly optimized in the CPU pipeline.
>
> On **ARM64**, this behavior is completely reversed. Accessing globals requires resolving a 64-bit address space using a fixed 32-bit instruction size, which forces a two-instruction page-offset sequence (`ADRP` to find the 4KB memory page, followed by `ADD` or `LDR` to locate the offset). In contrast, stack locals are accessed directly via offset addressing from the Stack Pointer register (`SP`), taking only a single instruction (e.g., `LDR d0, [sp, #offset]`). 
>
> Consequently, moving these variables to stack-allocated locals in `main` actually resulted in a **14% performance boost** on ARM64! What was a slight penalty on Intel/AMD x86 processors became a significant performance victory on ARM64 processors due to their RISC load-store architecture.

### Safer SIMD

We can make NEON intrinsics safe by ensuring at compile time that we're targeting a processor that supports them. On ARM64, this is trivially true — NEON is mandatory — but we'll be explicit:

```rust
#[cfg(target_feature = "neon")]
fn advance(
    bodies: &mut [body; BODIES_COUNT],
    position_Deltas: &mut [Interactions; 3],
    magnitudes: &mut Interactions,
) {
    // ...
}
```

The `#[cfg(target_feature = "neon")]` attribute means this function only exists when targeting a processor with NEON. On AArch64, that's *every* processor, so this attribute is effectively always true. But it formally satisfies Rust's safety requirements for the NEON intrinsics.

If you tried to compile for a hypothetical target without NEON (which doesn't exist for AArch64, but does for 32-bit ARM):

```bash
$ rustc -C target-feature=-neon nbody-5.rs
error[E0425]: cannot find function `advance` in this scope
  --> nbody-5.rs:294:13
   |
294|             advance(
   |             ^^^^^^^ not found in this scope
```

The function vanishes from compilation entirely, and any caller gets an error. This is a bit blunt — the error says "not found" rather than "not supported on this CPU" — but it *does* catch the mistake at compile time. See the [`core::arch`](https://doc.rust-lang.org/core/arch/index.html) module docs for more sophisticated approaches, including runtime feature detection and per-function SIMD enablement.

On ARM64, because NEON is universally available, this `#[cfg]` guard has essentially zero cost: it always evaluates to true, and no fallback path is ever needed.

### Turning `unsafe` Inside-Out

With the statics gone and NEON guarded by `#[cfg]`, we can remove `unsafe` from the function signature and use granular `unsafe` blocks inside:

Before:
```rust
magnitudes.as_vectors()[i] = vmulq_f64(
    vdivq_f64(vdupq_n_f64(0.01), distance_Squared),
    distance_Reciprocal,
);
```

After:
```rust
// Safety: this code is only compiled for processors that
// support NEON, so the SIMD operations are safe.
magnitudes.as_vectors()[i] = unsafe {
    vmulq_f64(
        vdivq_f64(vdupq_n_f64(0.01), distance_Squared),
        distance_Reciprocal,
    )
};
```

The `unsafe` block is small and contains only calls to NEON operations and references to local variables. A quick glance confirms it's only using SIMD — no pointer arithmetic, no memory corruption, no data races.

### Removing the `unsafe` Block from `main`

With all functions now safe, we can remove the `unsafe` block from `main`. But there's one remaining issue: `solar_Bodies` is a `static mut`, which is inherently `unsafe` to access.

The fix: convert it to a `const` starting state and copy it into a local:

```rust
// Before:
static mut solar_Bodies: [body; BODIES_COUNT] = [ ... ];

// After:
const STARTING_STATE: [body; BODIES_COUNT] = [ ... ];
```

And in `main`:

```rust
fn main() {
    let mut solar_Bodies = STARTING_STATE;    // Local copy!

    let mut position_Deltas: [Interactions; 3] =
        [Interactions { scalars: [0.; ROUNDED_INTERACTIONS_COUNT] }; 3];
    let mut magnitudes: Interactions =
        Interactions { scalars: [0.; ROUNDED_INTERACTIONS_COUNT] };

    // No unsafe here!
    offset_Momentum(&mut solar_Bodies);
    output_Energy(&mut solar_Bodies);
    let c = std::env::args().nth(1).unwrap().parse().unwrap();
    for _ in 0..c {
        advance(&mut solar_Bodies, &mut position_Deltas, &mut magnitudes)
    }
    output_Energy(&mut solar_Bodies);
}
```

`main` is now entirely safe. No `unsafe` keyword anywhere in the function.

> [!NOTE]
> **`main` is not special in Rust.** You might think: "But we're in `main`! `main` doesn't need to be reentrant!" Rust does not agree. `main` is just a function, and it must follow the same rules as any other function. In fact, you could technically call `main` from another function — which would be re-entering it, since everything ultimately runs from `main`. This is also true in C, but easy to forget. The Rust type system enforces this consistently.

## Evaluation

Full source code: [`src/nbody-5.rs`](../src/nbody-5.rs)

Let's summarize what we've accomplished:

1. `advance` is now safe to call.
2. The program will fail to compile when targeting a CPU without NEON (though all AArch64 CPUs have NEON).
3. The remaining `unsafe` bits inside `advance` are granular and easy to inspect.
4. `main` is now safe and reentrant.

### Binary Size Analysis

We compiled intermediate versions at each sub-step (5a = statics moved to main, 5b = unsafe blocks narrowed, 5 = solar_Bodies made local):

```bash
$ size nbody-4 nbody-5a nbody-5b nbody-5
   text    data     bss     dec     hex filename
 265608   10332    7432  283372  452ec nbody-4
 265808   10332    7112  283252  45274 nbody-5a
 265808   10332    7112  283252  45274 nbody-5b
 265888   10044    7112  283044  451a4 nbody-5
```

Removing the `static mut` arrays inside `advance` reduced the **`bss`** (BSS segment) size. BSS measures permanently dedicated *static* sections of RAM. This isn't a real reduction in peak RAM usage — the arrays simply move from BSS to the **stack**, which isn't accounted for in `size`. The program uses the same amount of RAM overall, but now uses transient stack memory instead of permanent global memory.

The `text` section grew by 80 bytes when we started initializing `solar_Bodies` from a `const` (step 5 vs 5b) — small additional code for the copy. Overall, the binary is 328 bytes *smaller* than nbody-4.

### Performance Comparison (250,000,000 Iterations)

Measuring at each sub-step reveals where the performance comes from:

- **`nbody-4` (Static Mutable Arrays):** `8.702s`
- **`nbody-5a` (Statics Moved to `main`):** `7.51s` → **14% faster** (ARM64 stack-addressing advantage!)
- **`nbody-5b` (Narrowed `unsafe` Blocks):** `7.51s` → negligible change (as expected — no algorithmic change)
- **`nbody-5` (Final: `solar_Bodies` Made Local):** `7.510s`

> [!NOTE]
> The original x86 tutorial noted a **0.8% performance *penalty*** when moving statics to locals. On ARM64, we saw the opposite: a **14% speedup**. This is the stack-vs-global addressing difference described in the architectural note above. Moving `position_Deltas` and `magnitudes` from global memory to stack variables is where this gain comes from. The further change to make `solar_Bodies` local (step 5) had negligible additional impact on performance.

#### Why are Stack Locals Faster on ARM64?

This behavior is highly specific to the ARM64 (AArch64) architecture:
1. **Instruction Limits:** ARM64 has a fixed instruction width of 32 bits (4 bytes). Because of this, instructions cannot directly encode absolute 64-bit memory addresses.
2. **Accessing Globals:** To load a global variable (`static mut`), the processor must use a two-instruction sequence: `ADRP` (Address Page) to calculate the 4KB memory page containing the variable, followed by an `ADD` or `LDR` instruction to get the specific offset within that page.
3. **Accessing Stack Locals:** Stack-allocated variables are stored relative to the Stack Pointer register (`SP`). Loading a stack variable requires a single, fast instruction: `LDR d0, [sp, #offset]`.

By replacing the mutable globals with stack-allocated local variables, we reduced instruction count and addressing overhead in the hot loop. Additionally, stack variables reside in memory pages that are highly likely to be hot in the L1 data cache, whereas global memory may require separate cache-line fetches. 

This is a case where refactoring to safer, reentrant Rust code directly unlocked a massive hardware-level optimization.

## Wrapping Up

Starting with a C program, we've produced an equivalent Rust program for ARM64:

- **No pointer arithmetic** or unchecked array indexing — eliminating buffer overruns and stack smashes.
- **No raw pointers** — relying on references to eliminate NULL pointer bugs and uninitialized memory access.
- **Fully reentrant and thread-safe** — we could use threads if needed.
- **Performance exceeds the C original** compiled with Clang by **17%**, and GCC by **70%**.
- **Binary is compact** when statically linked.

The remaining `unsafe` is confined to small NEON SIMD blocks inside `advance`, each with a clear safety comment. A code reviewer can find every `unsafe` block by searching and verify each one independently.

While we've finished our core task, the current code is very "C-like" Rust. In [Chapter 6](chapter_6.md), we'll look at how we'd write the program idiomatically — and discover that the simple version is actually *faster*.
