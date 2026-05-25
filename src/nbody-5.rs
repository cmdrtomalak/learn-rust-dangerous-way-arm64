// nbody-5.rs — Phase 5: Mostly-safe code
// Learn Rust the Dangerous Way (ARM64 Edition), Chapter 5
//
// Changes from Phase 4:
// - static mut working arrays moved to locals in main, passed by reference
// - advance is no longer unsafe fn — uses granular unsafe blocks for NEON
// - #[cfg(target_feature = "neon")] guards advance
// - solar_Bodies changed from static mut to const STARTING_STATE + local
// - main is now fully safe (no unsafe block)
//
// Build: rustc -C opt-level=3 -C target-cpu=native -C codegen-units=1 nbody-5.rs -o nbody-5
// Run:   ./nbody-5 50000000

#![allow(
    non_upper_case_globals,
    non_camel_case_types,
    non_snake_case,
)]

use std::arch::aarch64::*;
use std::f64::consts::PI;

#[repr(C)]
#[derive(Copy, Clone)]
struct body {
    position: [f64; 3],
    velocity: [f64; 3],
    mass: f64,
}

const SOLAR_MASS: f64 = 4. * PI * PI;
const DAYS_PER_YEAR: f64 = 365.24;
const BODIES_COUNT: usize = 5;

const INTERACTIONS_COUNT: usize =
    BODIES_COUNT * (BODIES_COUNT - 1) / 2;
const ROUNDED_INTERACTIONS_COUNT: usize =
    INTERACTIONS_COUNT + INTERACTIONS_COUNT % 2;

// Union for type-punning between f64 scalars and NEON vectors
#[repr(C)]
#[derive(Copy, Clone)]
union Interactions {
    scalars: [f64; ROUNDED_INTERACTIONS_COUNT],
    vectors: [float64x2_t; ROUNDED_INTERACTIONS_COUNT / 2],
}

impl Interactions {
    pub fn as_scalars(&mut self)
        -> &mut [f64; ROUNDED_INTERACTIONS_COUNT]
    {
        // Safety: f64 and float64x2_t have compatible representations.
        unsafe { &mut self.scalars }
    }

    pub fn as_vectors(&mut self)
        -> &mut [float64x2_t; ROUNDED_INTERACTIONS_COUNT / 2]
    {
        // Safety: f64 and float64x2_t have compatible representations.
        unsafe { &mut self.vectors }
    }
}

// Starting state is now a const — no more static mut for solar system data
const STARTING_STATE: [body; BODIES_COUNT] = [
    body { mass: SOLAR_MASS, position: [0.; 3], velocity: [0.; 3] },
    body {
        position: [ 4.84143144246472090e+00, -1.16032004402742839e+00, -1.03622044471123109e-01],
        velocity: [ 1.66007664274403694e-03 * DAYS_PER_YEAR, 7.69901118419740425e-03 * DAYS_PER_YEAR, -6.90460016972063023e-05 * DAYS_PER_YEAR],
        mass: 9.54791938424326609e-04 * SOLAR_MASS,
    },
    body {
        position: [ 8.34336671824457987e+00, 4.12479856412430479e+00, -4.03523417114321381e-01],
        velocity: [-2.76742510726862411e-03 * DAYS_PER_YEAR, 4.99852801234917238e-03 * DAYS_PER_YEAR, 2.30417297573763929e-05 * DAYS_PER_YEAR],
        mass: 2.85885980666130812e-04 * SOLAR_MASS,
    },
    body {
        position: [ 1.28943695621391310e+01, -1.51111514016986312e+01, -2.23307578892655734e-01],
        velocity: [ 2.96460137564761618e-03 * DAYS_PER_YEAR, 2.37847173959480950e-03 * DAYS_PER_YEAR, -2.96589568540237556e-05 * DAYS_PER_YEAR],
        mass: 4.36624404335156298e-05 * SOLAR_MASS,
    },
    body {
        position: [ 1.53796971148509165e+01, -2.59193146099879641e+01, 1.79258772950371181e-01],
        velocity: [ 2.68067772490389322e-03 * DAYS_PER_YEAR, 1.62824170038242295e-03 * DAYS_PER_YEAR, -9.51592254519715870e-05 * DAYS_PER_YEAR],
        mass: 5.15138902046611451e-05 * SOLAR_MASS,
    },
];

// SAFE function
fn offset_Momentum(bodies: &mut [body; BODIES_COUNT]) {
    for i in 0..BODIES_COUNT {
        for m in 0..3 {
            bodies[0].velocity[m] -=
                bodies[i].velocity[m] * bodies[i].mass / SOLAR_MASS;
        }
    }
}

// SAFE function
fn output_Energy(bodies: &mut [body; BODIES_COUNT]) {
    let mut energy = 0.;
    for i in 0..BODIES_COUNT {
        energy += 0.5 * bodies[i].mass * (
            bodies[i].velocity[0] * bodies[i].velocity[0]
          + bodies[i].velocity[1] * bodies[i].velocity[1]
          + bodies[i].velocity[2] * bodies[i].velocity[2]);

        for j in i+1..BODIES_COUNT {
            let mut position_Delta = [0.; 3];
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

// SAFE function (not marked unsafe fn)
// Only compiled when targeting a processor with NEON (all AArch64).
// Working arrays are passed in by reference instead of using static mut.
#[cfg(target_feature = "neon")]
fn advance(
    bodies: &mut [body; BODIES_COUNT],
    position_Deltas: &mut [Interactions; 3],
    magnitudes: &mut Interactions,
) {
    // Compute position deltas
    {
        let mut k = 0;
        for i in 0..BODIES_COUNT - 1 {
            for j in i+1..BODIES_COUNT {
                for m in 0..3 {
                    position_Deltas[m].as_scalars()[k] =
                        bodies[i].position[m] - bodies[j].position[m];
                }
                k += 1;
            }
        }
    }

    // Compute magnitudes using NEON SIMD
    for i in 0..ROUNDED_INTERACTIONS_COUNT / 2 {
        // Safety: NEON intrinsics are safe because this function is
        // only compiled for processors with NEON support.
        let mut position_Delta = unsafe {
            [vdupq_n_f64(0.); 3]
        };
        for m in 0..3 {
            position_Delta[m] = position_Deltas[m].as_vectors()[i];
        }

        let distance_Squared: float64x2_t = unsafe {
            vaddq_f64(
                vaddq_f64(
                    vmulq_f64(position_Delta[0], position_Delta[0]),
                    vmulq_f64(position_Delta[1], position_Delta[1]),
                ),
                vmulq_f64(position_Delta[2], position_Delta[2]),
            )
        };

        let mut distance_Reciprocal: float64x2_t = unsafe {
            vrsqrteq_f64(distance_Squared)
        };

        for _ in 0..2 {
            distance_Reciprocal = unsafe {
                vmulq_f64(
                    distance_Reciprocal,
                    vrsqrtsq_f64(
                        vmulq_f64(distance_Squared, distance_Reciprocal),
                        distance_Reciprocal,
                    ),
                )
            };
        }

        // Safety: NEON operations are safe on this target.
        magnitudes.as_vectors()[i] = unsafe {
            vmulq_f64(
                vdivq_f64(vdupq_n_f64(0.01), distance_Squared),
                distance_Reciprocal,
            )
        };
    }

    // Apply gravitational forces
    {
        let mut k = 0;
        for i in 0..BODIES_COUNT - 1 {
            for j in i+1..BODIES_COUNT {
                let i_mass_magnitude =
                    bodies[i].mass * magnitudes.as_scalars()[k];
                let j_mass_magnitude =
                    bodies[j].mass * magnitudes.as_scalars()[k];
                for m in 0..3 {
                    bodies[i].velocity[m] -=
                        position_Deltas[m].as_scalars()[k]
                        * j_mass_magnitude;
                    bodies[j].velocity[m] +=
                        position_Deltas[m].as_scalars()[k]
                        * i_mass_magnitude;
                }
                k += 1;
            }
        }
    }

    // Update positions
    for i in 0..BODIES_COUNT {
        for m in 0..3 {
            bodies[i].position[m] += 0.01 * bodies[i].velocity[m];
        }
    }
}

// main is now FULLY SAFE — no unsafe block at all
fn main() {
    let mut solar_Bodies = STARTING_STATE;

    let mut position_Deltas: [Interactions; 3] =
        [Interactions { scalars: [0.; ROUNDED_INTERACTIONS_COUNT] }; 3];
    let mut magnitudes: Interactions =
        Interactions { scalars: [0.; ROUNDED_INTERACTIONS_COUNT] };

    offset_Momentum(&mut solar_Bodies);
    output_Energy(&mut solar_Bodies);

    let c: usize = std::env::args().nth(1).unwrap().parse().unwrap();
    for _ in 0..c {
        advance(&mut solar_Bodies, &mut position_Deltas, &mut magnitudes)
    }
    output_Energy(&mut solar_Bodies);
}
