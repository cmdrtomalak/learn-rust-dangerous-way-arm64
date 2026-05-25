// nbody-4.rs — Phase 4: Union-based type punning
// Learn Rust the Dangerous Way (ARM64 Edition), Chapter 4
//
// Changes from Phase 3:
// - Align16 wrapper replaced with Interactions union
// - Union provides safe accessors as_scalars() and as_vectors()
// - Pointer casting centralized into safe API
//
// Build: rustc -C opt-level=3 -C target-cpu=native -C codegen-units=1 nbody-4.rs -o nbody-4
// Run:   ./nbody-4 50000000

#![allow(
    non_upper_case_globals,
    non_camel_case_types,
    non_snake_case,
)]

use std::arch::aarch64::*;
use std::f64::consts::PI;

#[repr(C)]
struct body {
    position: [f64; 3],
    velocity: [f64; 3],
    mass: f64,
}

const SOLAR_MASS: f64 = 4. * PI * PI;
const DAYS_PER_YEAR: f64 = 365.24;
const BODIES_COUNT: usize = 5;

static mut solar_Bodies: [body; BODIES_COUNT] = [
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

fn offset_Momentum(bodies: &mut [body; BODIES_COUNT]) {
    for i in 0..BODIES_COUNT {
        for m in 0..3 {
            bodies[0].velocity[m] -=
                bodies[i].velocity[m] * bodies[i].mass / SOLAR_MASS;
        }
    }
}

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

unsafe fn advance(bodies: &mut [body; BODIES_COUNT]) {
    const INTERACTIONS_COUNT: usize =
        BODIES_COUNT * (BODIES_COUNT - 1) / 2;
    const ROUNDED_INTERACTIONS_COUNT: usize =
        INTERACTIONS_COUNT + INTERACTIONS_COUNT % 2;

    // Union replaces Align16 — provides both f64 and float64x2_t views
    // with automatic alignment inheritance from float64x2_t (16 bytes).
    #[repr(C)]
    #[derive(Copy, Clone)]
    union Interactions {
        scalars: [f64; ROUNDED_INTERACTIONS_COUNT],
        vectors: [float64x2_t; ROUNDED_INTERACTIONS_COUNT / 2],
    }

    impl Interactions {
        /// Safe accessor: view storage as f64 scalars.
        pub fn as_scalars(&mut self)
            -> &mut [f64; ROUNDED_INTERACTIONS_COUNT]
        {
            // Safety: f64 and float64x2_t have compatible in-memory
            // representations, so accessing either union member is
            // safe in any order.
            unsafe { &mut self.scalars }
        }

        /// Safe accessor: view storage as NEON float64x2_t vectors.
        pub fn as_vectors(&mut self)
            -> &mut [float64x2_t; ROUNDED_INTERACTIONS_COUNT / 2]
        {
            // Safety: same as above.
            unsafe { &mut self.vectors }
        }
    }

    static mut position_Deltas: [Interactions; 3] =
        [Interactions { scalars: [0.; ROUNDED_INTERACTIONS_COUNT] }; 3];
    static mut magnitudes: Interactions =
        Interactions { scalars: [0.; ROUNDED_INTERACTIONS_COUNT] };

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
        let mut position_Delta = [vdupq_n_f64(0.); 3];
        for m in 0..3 {
            position_Delta[m] = position_Deltas[m].as_vectors()[i];
        }

        let distance_Squared: float64x2_t = vaddq_f64(
            vaddq_f64(
                vmulq_f64(position_Delta[0], position_Delta[0]),
                vmulq_f64(position_Delta[1], position_Delta[1]),
            ),
            vmulq_f64(position_Delta[2], position_Delta[2]),
        );

        let mut distance_Reciprocal: float64x2_t =
            vrsqrteq_f64(distance_Squared);

        for _ in 0..2 {
            distance_Reciprocal = vmulq_f64(
                distance_Reciprocal,
                vrsqrtsq_f64(
                    vmulq_f64(distance_Squared, distance_Reciprocal),
                    distance_Reciprocal,
                ),
            );
        }

        magnitudes.as_vectors()[i] = vmulq_f64(
            vdivq_f64(vdupq_n_f64(0.01), distance_Squared),
            distance_Reciprocal,
        );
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

fn main() {
    unsafe {
        offset_Momentum(&mut solar_Bodies);
        output_Energy(&mut solar_Bodies);

        let c = std::env::args().nth(1).unwrap().parse().unwrap();
        for _ in 0..c {
            advance(&mut solar_Bodies)
        }
        output_Energy(&mut solar_Bodies);
    }
}
