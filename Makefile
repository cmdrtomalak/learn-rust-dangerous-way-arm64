# Makefile for Learn Rust the Dangerous Way (ARM64/NEON)
# Compiles both C and Rust implementations with high optimizations

CC_GCC   = gcc
CC_CLANG = clang
RUSTC    = rustc

COPT     = -O3 -march=native -funroll-loops
RUSTOPT  = -C opt-level=3 -C target-cpu=native -C codegen-units=1

C_SRC    = src/nbody.c
RUST_SRCS = $(wildcard src/nbody-*.rs)
RUST_BINS = $(patsubst src/nbody-%.rs,nbody-%,$(RUST_SRCS))

ALL_BINS = nbody-c-gcc nbody-c-clang $(RUST_BINS)

.PHONY: all clean run-all benchmark

all: $(ALL_BINS)

# Compile C using GCC
nbody-c-gcc: $(C_SRC)
	@echo "Compiling C version with GCC..."
	$(CC_GCC) $(COPT) $< -o $@ -lm

# Compile C using Clang
nbody-c-clang: $(C_SRC)
	@echo "Compiling C version with Clang..."
	$(CC_CLANG) $(COPT) $< -o $@ -lm

# Compile Rust examples
nbody-%: src/nbody-%.rs
	@echo "Compiling Rust example $*..."
	$(RUSTC) $(RUSTOPT) $< -o $@

# Run all implementations with 1000 iterations to verify correctness
run-all: all
	@echo "=== Verifying Correctness ==="
	@for bin in $(ALL_BINS); do \
		echo -n "$$bin: "; \
		./$$bin 1000 | tr '\n' ' '; \
		echo ""; \
	done

# Run hyperfine benchmark comparing all phases (50M iterations)
benchmark: all
	@if command -v hyperfine >/dev/null 2>&1; then \
		hyperfine --warmup 3 --runs 5 \
			'./nbody-c-gcc 250000000' \
			'./nbody-c-clang 250000000' \
			'./nbody-1 250000000' \
			'./nbody-2 250000000' \
			'./nbody-3 250000000' \
			'./nbody-4 250000000' \
			'./nbody-5 250000000' \
			'./nbody-6 250000000'; \
	else \
		echo "Error: hyperfine is not installed. Run 'cargo install hyperfine' first."; \
	fi

clean:
	@echo "Cleaning compiled binaries..."
	rm -f $(ALL_BINS)
