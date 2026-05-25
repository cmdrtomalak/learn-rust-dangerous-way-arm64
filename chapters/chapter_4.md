# Chapter 4: A More Perfect Union — ARM64 Edition

*Learn Rust the Dangerous Way (ARM64), Part 4*

[Series Overview](../README.md) | Previous: [Chapter 3](chapter_3.md) | Next: [Chapter 5](chapter_5.md)

---

In [Chapter 3](chapter_3.md) we found that our use of uninitialized memory was a premature optimization that didn't actually improve performance. This left us with only one remaining `unsafe` function: `advance`. And it's a doozy.

In this part, we'll begin corralling its unsafe optimizations into more clearly safe code, by replacing arbitrary pointer casting with a lightweight abstraction.

## Refresher on Type Punning in `advance`

`advance` is the hottest function in our program, called repeatedly to step the solar system simulation forward by tiny increments. Part of its speed comes from using NEON SIMD for most of its math, processing two `f64` values simultaneously with each vector operation.

But `advance` is the *only* code that uses NEON. The data structures are defined using simple `f64` arrays, not vectors. To bridge the gap, `advance` arranges the `f64`s in memory with 16-byte alignment, and then **reinterprets** them as `float64x2_t` vectors at basically no runtime cost, by casting the type of a pointer.

This is a powerful tool. It's also a fantastic way to shoot yourself in the foot if you're not careful! If the types have different sizes, if the alignment is wrong, if padding appears in different places — we've got undefined behavior. Best case, a portability issue; worst case, an intermittent crash hiding a security exploit.

As of the end of [Chapter 3](chapter_3.md), our program contains two cases of pointer casting. Here's one:

```rust
position_Delta[m] = *(&position_Deltas[m].0 as *const f64
    as *const float64x2_t).add(i);
```

This loads up the `float64x2_t` array `position_Delta` with copies of pairs of `f64` taken from `position_Deltas`. Let's pick it apart:

1. `&position_Deltas[m].0` takes the address of the underlying `f64` array as a reference.
2. `as *const f64` converts the reference to a raw pointer (now unsafe to dereference, but we can do pointer arithmetic on it).
3. `as *const float64x2_t` changes the pointer type to point at NEON vectors.
4. `*(...).add(i)` performs unchecked array indexing. Because the pointer now points to vectors, this loads a vector.

## Is It Safe?

The unsafe code can be safe *if* we uphold these rules:

1. **Alignment:** The `f64` array must be aligned like a `float64x2_t` (16 bytes). We ensured this with the `Align16` struct from Chapter 1.

2. **Size compatibility:** The array must be a whole number of `float64x2_t` in length. Since a `float64x2_t` consists of two `f64`s, the array length must be even. We ensured this via `ROUNDED_INTERACTIONS_COUNT`.

3. **Bounds:** `i` must stay within `0..ROUNDED_INTERACTIONS_COUNT / 2`. The surrounding `for` loop ensures this.

4. **Representation compatibility:** Any two `f64`s must form a valid `float64x2_t`. This is true by definition: `float64x2_t` is literally a pair of `f64`s.

5. **Initialization:** The array must contain initialized memory. It's initialized just above this code.

> [!NOTE]
> **ARM64 advantage:** On ARM64, `float64x2_t` is a simple 128-bit NEON register type with no special padding or encoding concerns. The representation is always two contiguous `f64` values in memory order. This makes type-punning between `[f64; 2]` and `float64x2_t` straightforward and well-defined, perhaps even more so than on x86 where `__m128d` has some historical baggage with MMX state.

## Type Punning via `union`

When we need to interpret memory as either one type or another, we can use a `union` — a cleaner alternative to pointer casting.

A `union` in Rust is equivalent to a `union` in C: it looks like a struct, but all fields exist simultaneously, superimposed over one another. For our program, which uses fixed-length arrays of `f64` that are sometimes interpreted as arrays of `float64x2_t`, we can write:

```rust
#[repr(C)]
union Interactions {
    scalars: [f64; ROUNDED_INTERACTIONS_COUNT],
    vectors: [float64x2_t; ROUNDED_INTERACTIONS_COUNT / 2],
}
```

Accessing `vectors[i]` reads the same memory as the pair `scalars[2*i]` and `scalars[2*i + 1]`.

This has a subtle advantage: a `union` inherits the alignment of its most strictly aligned member. Our `Interactions` type is automatically aligned like a `float64x2_t` (16 bytes), and we no longer need a separate `#[repr(align(16))]` wrapper like before!

With this union, the earlier pointer-casting line becomes:

```rust
position_Delta[m] = position_Deltas[m].vectors[i];
```

Much simpler! We get checked indexing (the compiler can prove `i` is in bounds), and no manual pointer arithmetic.

Despite using checked indexing, this line is still `unsafe` — in Rust, accesses to `union` fields are always `unsafe`, because the compiler can't verify which field was last written. But the *kind* of unsafety is more contained and easier to reason about.

## How Actual Rust Programs Use `unsafe`

In practice, most Rust programs don't directly use `unsafe`, but they *do* use it — hidden in safe abstractions. You can use `Vec` without writing any `unsafe` code, but you cannot *implement* `Vec` without it.

Our goal is to produce abstractions like `Vec`: get the dangerous bits right under the hood, in a way that callers can't mess up.

Let's provide a safe API to our union:

```rust
#[repr(C)]
union Interactions {
    scalars: [f64; ROUNDED_INTERACTIONS_COUNT],
    vectors: [float64x2_t; ROUNDED_INTERACTIONS_COUNT / 2],
}

impl Interactions {
    /// Returns a mutable reference to the storage as `f64`s.
    pub fn as_scalars(&mut self)
        -> &mut [f64; ROUNDED_INTERACTIONS_COUNT]
    {
        // Safety: the in-memory representation of `f64` and
        // `float64x2_t` is compatible, so accesses to the union
        // members are safe in any order.
        unsafe { &mut self.scalars }
    }

    /// Returns a mutable reference to the storage as NEON vectors.
    pub fn as_vectors(&mut self)
        -> &mut [float64x2_t; ROUNDED_INTERACTIONS_COUNT / 2]
    {
        // Safety: same as above — the representations are
        // compatible and alignment is guaranteed by the union.
        unsafe { &mut self.vectors }
    }
}
```

The `impl` block provides **safe accessors** for the otherwise-unsafe union members. This is a common pattern in low-level Rust:

1. We have a chunk of `unsafe` code that we've convinced ourselves can be used safely under certain conditions.
2. We add a `// Safety:` comment explaining why we believe this is safe.
3. We write a wrapper function that ensures the requirements are met, and *don't* mark it `unsafe`.
4. We expose the wrapper function via `pub`, while keeping the raw union members private.

> [!TIP]
> This `// Safety:` documentation convention is universal enough in the Rust community that the linter, `clippy`, now expects it on all `unsafe` blocks.

## Using the Safe API

Initializing our array as `f64`s now looks like this:

```rust
position_Deltas[m].as_scalars()[k] =
    bodies[i].position[m] - bodies[j].position[m];
```

And using its contents as NEON vectors:

```rust
position_Delta[m] = position_Deltas[m].as_vectors()[i];
```

Clean, readable, and the only `unsafe` code is inside the `Interactions` implementation — not scattered throughout `advance`.

## Evaluation

Full source code: [`src/nbody-4.rs`](../src/nbody-4.rs)

The compiler compiles the union accessors into direct memory operations. We can verify the zero-cost claim two ways. First, binary size:

```bash
$ size nbody-3 nbody-4
   text    data     bss     dec     hex filename
 265640   10332    7432  283404   4530c nbody-3
 265640   10332    7432  283404   4530c nbody-4
```

Identical sizes. When binaries are the same size, they're almost certainly producing the same machine code. Confirm with an objdump diff:

```bash
$ diff <(objdump -d --demangle nbody-3) \
       <(objdump -d --demangle nbody-4)
2c2
< nbody-3: file format elf64-littleaarch64
---
> nbody-4: file format elf64-littleaarch64
```

Only the filename changed. The `Interactions` abstraction is a true **zero-cost abstraction**: it yields the same execution speed while centralizing `unsafe` blocks. Timing confirms:

- **`nbody-3` (Pointer Casting):** `8.706s`
- **`nbody-4` (Union Type-Punning):** `8.702s`

> [!IMPORTANT]
> **This change would work equally well in C.** Unions are a more specific and explicit way of treating memory as two different types, and are much harder to mess up than arbitrary pointer arithmetic. Rust further nudges us toward the union approach by making it easier to write and wrap in a safe API. If I were writing this C code from scratch, I'd use a union too.

> [!NOTE]
> **A caveat on `pub` visibility:** Because the `Interactions` union is defined in the *same file* as `advance`, the `pub` on our accessors doesn't actually provide any protection — code in the same file can still access the union members directly. In truly idiomatic Rust, we'd move the union into a **separate module**, which would force all outside code to use only the `pub` accessors and not directly touch the private union fields. For the purposes of this tutorial, we're keeping everything in one file.

## Next Steps

We've dealt with the most obvious `unsafe` code in `advance` and centralized its dangerous bits into difficult-to-abuse wrappers. But there are still two flavors of `unsafe` happening: mutable statics and SIMD intrinsics.

In [Chapter 5](chapter_5.md), we'll fix one and fence in the other, producing a safe version of `advance`.
