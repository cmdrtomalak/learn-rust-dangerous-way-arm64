# Chapter 2: References Available Upon Request — ARM64 Edition

*Learn Rust the Dangerous Way (ARM64), Part 2*

[Series Overview](../README.md) | Previous: [Chapter 1](chapter_1.md) | Next: [Chapter 3](chapter_3.md)

---

In [Chapter 1](chapter_1.md) we took an optimized C program and translated it to an equivalent Rust program for ARM64 with NEON SIMD, complete with all the `unsafe` weirdness: uninitialized variables, pointer casting and arithmetic, etc.

In this section, we'll begin using Rust's features to make the program incrementally more robust, while keeping performance unchanged. Specifically, we'll introduce **references**.

## Cleaning Up `offset_Momentum`

Here's the code we ended up with in Chapter 1:

```rust
unsafe fn offset_Momentum(bodies: *mut body) {
    for i in 0..BODIES_COUNT {
        for m in 0..3 {
            (*bodies.add(0)).velocity[m] -=
                (*bodies.add(i)).velocity[m]
                * (*bodies.add(i)).mass / SOLAR_MASS;
        }
    }
}
```

Despite its oddness, this function is only doing one `unsafe` thing: accessing memory through raw pointers. We can fix this and get to safe Rust in one move.

### Why Should This Be in Safe Rust?

Because it will make the code shorter and clearer, but more importantly, it will make the code more robust to certain kinds of bugs. Let's think about how the current implementation — and its C ancestor — can fail.

**NULL pointers:** A function that accepts a pointer argument can receive `NULL`. Many C functions define specific behavior for NULL (like optional out-parameters), so it's not always clear where NULL is okay and where it isn't. If the caller passes NULL to `offset_Momentum`, it will access arbitrary memory at low addresses. Best case: immediate crash. Worst case: silent data corruption.

We could defend against this by checking for NULL at runtime, but this has costs: extra code, branches, and we have to *remember* to insert checks everywhere.

**Implied array bounds:** Under the hood, `offset_Momentum` assumes that the `bodies` pointer points to at least `BODIES_COUNT` structs. Nothing about the function's signature communicates this requirement:

```rust
// The signature tells you nothing about the required array length
fn offset_Momentum(bodies: *mut body);
```

Misusing this function is trivially easy:
```rust
let mut b = body { /* ... */ };
offset_Momentum(&mut b as *mut body); // Reads off the end of a single struct!
```

**Uninitialized memory:** Sometimes a function receives a pointer to write-only memory. Other times, it reads and writes. `offset_Momentum` reads and writes — calling it on uninitialized memory is bad. This fact is invisible in the type signature.

**Local vs. global reasoning:** Our program doesn't contain any of these errors. But to verify that, you need to read *both* the functions and their callers. In a bigger program with complex dataflow, you might need to read the *entire* program.

This is **global reasoning** — it's hard and error-prone. The alternative is **local reasoning**: convincing yourself that a part of a program is correct by reading only that part. Safe Rust is designed to assist with local reasoning.

### Improving Robustness with References

Instead of raw pointers, we'll use Rust's **references**. To the computer, a reference is exactly the same as a pointer. But to the programmer, a reference is a pointer with additional rules:

1. It can't be null.
2. It must point to initialized memory.
3. It doesn't support pointer arithmetic (no implicit "pointer to start of array").

These rules are checked at compile time and have **zero runtime cost**. In fact, they can enable compiler optimizations that aren't possible in C.

> [!NOTE]
> C++ also contains something called a "reference." While Rust uses the same `&` syntax, **Rust references are not the same thing as C++ references**. C++ references are essentially aliases with restricted reassignment. Rust references additionally carry lifetime, aliasing, and mutability rules that are enforced by the borrow checker at compile time. Don't let the shared syntax fool you.

Here's the new version:

```rust
//   ,------------------------- Note 1: no 'unsafe'
//   |   ,-------------- Note 2: reference to fixed-size array
//   v   v
fn offset_Momentum(bodies: &mut [body; BODIES_COUNT]) {
    for i in 0..BODIES_COUNT {
        for m in 0..3 {
            //  v----------------------------------- Note 3: direct indexing
            bodies[0].velocity[m] -=
                bodies[i].velocity[m]
                * bodies[i].mass / SOLAR_MASS;
        }
    }
}
```

**Note 1:** We've switched from `*mut` to `&mut` — requiring the caller to pass a reference instead of a pointer. The caller is now responsible for ensuring all the reference rules hold (usually for free), so we don't need to check for violations.

**Note 2:** We require a reference to an array of *exactly* `BODIES_COUNT` structs. If the caller references an array of fewer elements, they get a compile error. No ambiguity, no off-by-one.

**Note 3:** Now that we're guaranteed a valid array, we can use normal `bodies[i]` indexing. The compiler can prove that our indices `0..BODIES_COUNT` are always within bounds, so it generates no runtime bounds-checking code.

With these changes, `offset_Momentum` is no longer marked `unsafe`: it isn't doing any unsafe actions, and it doesn't provide the caller with the ability to violate memory safety.

We also update the callsite in `main`:

```rust
fn main() {
    unsafe {
        offset_Momentum(&mut solar_Bodies);        // Changed!
        output_Energy(solar_Bodies.as_mut_ptr());
        let c = std::env::args().nth(1).unwrap().parse().unwrap();
        for _ in 0..c {
            advance(solar_Bodies.as_mut_ptr())
        }
        output_Energy(solar_Bodies.as_mut_ptr());
    }
}
```

Here we fulfill all the requirements of a reference without runtime cost:
- Since we're taking the address of a named `static`, the result isn't null, by definition.
- Statics get initialized, so we're not creating a reference to uninitialized memory.
- The type of the array matches.

> [!WARNING]
> There is one requirement of `&mut` references that I haven't fully addressed yet: they must **not alias one another** — a more aggressive version of C's `restrict`. We satisfy that requirement here, but in a way that is fragile: we're taking a `&mut` of a `static`, and the compiler is relying on there being no other `&mut` to that same static at the same time. I'll explain why this is fragile, and how to fix it completely, in Chapter 5.

We can apply this same technique to `output_Energy` as well — switching its parameter from a raw pointer to an array reference.

## Evaluation

Full source code: [`src/nbody-2.rs`](../src/nbody-2.rs)

### Inspecting the Machine Code

Changing `output_Energy` to use references produces nearly identical machine code. Because the compiler now knows that the `bodies` array contains exactly `BODIES_COUNT` elements, it becomes somewhat more aggressive about unrolling and pipelining the computation loop.

You can verify that two binaries are identical using a quick diff of their disassembly:

```bash
$ diff <(objdump -d --demangle nbody-1) \
       <(objdump -d --demangle nbody-2)
2c2
< nbody-1:     file format elf64-littleaarch64
---
> nbody-2:     file format elf64-littleaarch64
```

When only the filename line differs, the binaries are **functionally identical** — the compiler produced the exact same machine code. This is a quick and reliable way to verify that a refactoring hasn't changed performance characteristics.

> [!TIP]
> On ARM64, you can disassemble the binary with `objdump -d --demangle nbody-2` just like on x86. ARM64 instructions are always 4 bytes, making the disassembly listing somewhat easier to navigate than variable-length x86 instructions.

### Measuring the Performance

Measuring the execution times of the raw pointer version (`nbody-1`) against the array reference version (`nbody-2`) confirms that references do not impose any runtime penalty:

- **`nbody-1` (Raw Pointers):** `8.945s`
- **`nbody-2` (Safe References):** `8.714s`

Not only is performance preserved, but the safe reference version is slightly faster (by ~2%). By giving the compiler guaranteed alignment and array bounds information directly in the type signature, the LLVM backend can generate slightly better register layouts and loop scheduling.

We have gained complete compile-time memory safety in these two functions while keeping (or slightly improving) performance.

## Conclusion

We used references to make more of the program's behavior explicit. This helps the reader understand the code with local reasoning, and it helps the compiler generate slightly better code.

Without reading the whole program, or even understanding the problem we're solving, a reviewer can look at `offset_Momentum` and see, structurally, that it is free of memory safety bugs and data races.

> [!NOTE]
> **ARM64 note:** The performance equivalence of references vs. pointers is even more pronounced on ARM64. Because ARM64 uses PC-relative addressing rather than absolute addresses, the compiler's addressing modes are similar regardless of whether you use a reference or a pointer. Both compile to the same `LDR`/`STR` instructions with offset addressing.

In [Chapter 3](chapter_3.md), we'll look at the program's use of uninitialized memory.
