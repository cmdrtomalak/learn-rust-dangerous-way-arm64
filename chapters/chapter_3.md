# Chapter 3: Measure What You Optimize — ARM64 Edition

*Learn Rust the Dangerous Way (ARM64), Part 3*

[Series Overview](../README.md) | Previous: [Chapter 2](chapter_2.md) | Next: [Chapter 4](chapter_4.md)

---

In [Chapter 2](chapter_2.md) we introduced Rust references, which was enough to convert one of our functions into safe Rust. The others are still `unsafe` for several reasons. In this brief section, we tackle the easiest one: deliberate use of uninitialized memory.

## Refreshing Your (Uninitialized) Memory

At the end of Chapter 2, our program looked like this: [`src/nbody-2.rs`](../src/nbody-2.rs)

There are two places in the original C program — and thus in our Rust translation — where the author deliberately left a local variable uninitialized, to be filled in later. The motivation is almost certainly performance: avoiding redundant initialization of memory that will immediately be overwritten.

Often, the easiest way to improve performance is to make the software do less. Imagine decompressing a gigabyte of data into RAM using a single allocation. Zeroing the memory first is wasted effort — every byte will be overwritten with valid data anyway.

Many "safe" languages don't give you the choice: your memory *will* be initialized. Both Rust and C let the programmer decide, and this can be a useful tool. For instance, Rust's `Vec` uses uninitialized memory under the hood when you pre-allocate capacity without filling it in.

In C, uninitialized variables are easy to overlook — you're looking for something that *isn't there*:

```c
double position_Delta[3];
for (intnative_t m = 0; m < 3; ++m)
    position_Delta[m] = initial_value_here;
```

The declaration `double position_Delta[3];` creates an uninitialized array. The most convenient thing to type is also, usually, the dangerous one.

In Rust, you have to be explicit about it:

```rust
let mut position_Delta = [mem::MaybeUninit::<f64>::uninit(); 3];
for m in 0..3 {
    position_Delta[m].as_mut_ptr().write(initial_value_here);
}
let position_Delta: [f64; 3] = mem::transmute(position_Delta);
```

That's a lot of ceremony. Compare to simply initializing with zeros:

```rust
let mut position_Delta = [0.; 3];
for m in 0..3 {
    position_Delta[m] = initial_value_here;
}
```

Much shorter and clearer! But taken at face value, it's doing around 2× the work. Is it really, though? There's one way to find out: measure it.

## Measuring

If we replace all uses of uninitialized memory with the simpler zero-initialized equivalent, how do the results compare?

```bash
$ size nbody-2 nbody-3
   text    data     bss     dec     hex filename
 226776   10744     888  238408   3a348 nbody-2
 226776   10744     888  238408   3a348 nbody-3
```

They're *exactly* the same size. That's often a hint that the compiler output didn't change. Let's check:

```bash
$ diff <(objdump -d --demangle nbody-2) \
       <(objdump -d --demangle nbody-3)
2c2
< nbody-2:     file format elf64-littleaarch64
---
> nbody-3:     file format elf64-littleaarch64
```

Only the filename changed. The binaries are identical.

Our benchmark results confirm this, showing that they run in identical time (within measurement noise):
- **`nbody-2` (Uninitialized):** `8.714s`
- **`nbody-3` (Zero-Initialized):** `8.706s`

The compiler noticed that we initialized the array and then immediately overwrote every element. The zeros were **dead stores**, and the compiler applied **dead store elimination** to remove them. This isn't unique to `rustc` — back-porting this change to C shows that GCC and Clang do the same thing.

For small and predictably-sized structures — the sort of thing you'd allocate on the stack — it's almost never a performance win to use uninitialized memory. Dead store elimination is the sort of thing modern compilers do while wearing a blindfold and riding a unicycle.

> [!NOTE]
> **x86 vs. ARM64: Instruction-Level Store Elisions**
>
> On x86-64, zeroing an array typically compiles to vector stores (`vmovdqu`), general-purpose register stores (`mov`), or a string store instruction (`rep stosq`) depending on the array's size and alignment. The compiler must analyze variable-length instructions to perform Dead Store Elimination (DSE).
>
> On **ARM64**, AArch64 uses a load/store RISC architecture where memory is accessed strictly via explicit memory instructions. The compiler can easily analyze store lifetimes. When zero-initializing small arrays on the stack, the compiler would normally generate Store Pair (`STP`) instructions (which write two 64-bit registers to memory in a single cycle). Because of DSE, the compiler completely elides the generation of these `STP` and `STR` instructions, meaning the CPU registers are never written to the stack frame at all, and no memory bandwidth is wasted.
>
> For small structures, using `MaybeUninit` to save cycles is a premature optimization on both x86 and ARM64. Let the compiler do the work.

For small, predictably-sized structures — the sort of thing you'd allocate on the stack — it's almost never a performance win to use uninitialized memory. Dead store elimination is the sort of thing modern compilers do effortlessly.

## A Safe Version of `output_Energy`

Not only is the new version simpler, it's also **safe**. The code no longer relies on features that, if misused, can break memory safety. In fact, uninitialized memory was the *only* unsafe aspect remaining in `output_Energy`. We can verify this by removing the `unsafe` keyword and recompiling. If it compiles, we're good.

Here's the new safe version:

```rust
fn output_Energy(bodies: &mut [body; BODIES_COUNT]) {
    let mut energy = 0.;
    for i in 0..BODIES_COUNT {
        energy += 0.5 * bodies[i].mass * (
            bodies[i].velocity[0] * bodies[i].velocity[0]
          + bodies[i].velocity[1] * bodies[i].velocity[1]
          + bodies[i].velocity[2] * bodies[i].velocity[2]);

        for j in i+1..BODIES_COUNT {
            let mut position_Delta = [0.; 3];   // Simple zero-init!
            for m in 0..3 {
                position_Delta[m] =
                    bodies[i].position[m] - bodies[j].position[m];
            }
            energy -= bodies[i].mass * bodies[j].mass
                / f64::sqrt(
                    position_Delta[0] * position_Delta[0]
                  + position_Delta[1] * position_Delta[1]
                  + position_Delta[2] * position_Delta[2]
                );
        }
    }
    println!("{:.9}", energy);
}
```

No `unsafe`, no `MaybeUninit`, no `transmute`. Just straightforward code that the compiler can verify for safety.

## What Have We Learned?

Since the function is missing the `unsafe` modifier and contains no `unsafe` blocks in its body, we don't need to read the rest of the program to know that this function can't:

- Dereference a null pointer,
- Read off the end of an array,
- Use uninitialized memory inappropriately.

This means less debugging for us and fewer possible security exploits for our users.

Optimizations usually add complexity. The complexity is often worthwhile. But if the "optimization" doesn't improve performance, then we've added complexity for no good reason. In the case of optimizations that do subtle things with memory, there's also a real risk that the added complexity introduces crashing bugs and security flaws.

Unless you're writing assembly language, your program is **not** a list of literal instructions that a computer will obey. It will be analyzed, massaged, optimized, and scheduled by an intermediary — in the case of Rust and C, that's the compiler. This is why, if you have demanding performance requirements, it's critical to **check that your optimizations have done what you expect**, by looking — directly or indirectly — at the compiler's output.

In this case, a reasonable-looking optimization in the C program turns out to have been unnecessary in both C and Rust. Because this optimization required `unsafe` features, and safe code makes us think and type less, Rust gave us an incentive to double- and triple-check. Without this incentive, we might not have tried.

> [!IMPORTANT]
> Several times, I've applied "optimizations" in Rust programs that used `unsafe` operations in clever ways, only to find that the equivalent, "naïve" safe code is just as fast or even faster. While I may be clever, **the compiler is also clever**, and the performance of a program is the result of a *dialogue* between the two of us. Don't skip the dialogue — measure first.

## Where Next?

The uninitialized variables were the last bits that can be trivially made safe. Now we must turn our focus to the `advance` function, where the real NEON SIMD optimizations live.

The optimizations in `advance` *require* unsafe code. Instead of eliminating it so the compiler can prove our code safe, we must switch to a more subtle technique: **corralling it into small sections** so that we, the programmer, can verify it with local reasoning.

Full source code: [`src/nbody-3.rs`](../src/nbody-3.rs)

This is the topic of [Chapter 4](chapter_4.md).
