// nbody-1.rs — Phase 1: Direct unsafe translation with ARM64 NEON
// Learn Rust the Dangerous Way (ARM64 Edition), Chapter 1
//
// This is a direct, ugly translation of the C nbody benchmark
// into unsafe Rust using ARM64 NEON SIMD intrinsics.
//
// Build: rustc -C opt-level=3 -C target-cpu=native -C codegen-units=1 nbody-1.rs -o nbody-1
// Run:   ./nbody-1 50000000

#![allow(
    non_upper_case_globals,
    non_camel_case_types,
    non_snake_case,
)]

use std::mem;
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
    body {
        // Sun
        mass: SOLAR_MASS,
        position: [0.; 3],
        velocity: [0.; 3],
    },
    body {
        // Jupiter
        position: [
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
    body {
        // Saturn
        position: [
            8.34336671824457987e+00,
            4.12479856412430479e+00,
           -4.03523417114321381e-01,
        ],
        velocity: [
           -2.76742510726862411e-03 * DAYS_PER_YEAR,
            4.99852801234917238e-03 * DAYS_PER_YEAR,
            2.30417297573763929e-05 * DAYS_PER_YEAR,
        ],
        mass: 2.85885980666130812e-04 * SOLAR_MASS,
    },
    body {
        // Uranus
        position: [
            1.28943695621391310e+01,
           -1.51111514016986312e+01,
           -2.23307578892655734e-01,
        ],
        velocity: [
            2.96460137564761618e-03 * DAYS_PER_YEAR,
            2.37847173959480950e-03 * DAYS_PER_YEAR,
           -2.96589568540237556e-05 * DAYS_PER_YEAR,
        ],
        mass: 4.36624404335156298e-05 * SOLAR_MASS,
    },
    body {
        // Neptune
        position: [
            1.53796971148509165e+01,
           -2.59193146099879641e+01,
            1.79258772950371181e-01,
        ],
        velocity: [
            2.68067772490389322e-03 * DAYS_PER_YEAR,
            1.62824170038242295e-03 * DAYS_PER_YEAR,
           -9.51592254519715870e-05 * DAYS_PER_YEAR,
        ],
        mass: 5.15138902046611451e-05 * SOLAR_MASS,
    },
];

unsafe fn offset_Momentum(bodies: *mut body) {
    for i in 0..BODIES_COUNT {
        for m in 0..3 {
            (*bodies.add(0)).velocity[m] -=
                (*bodies.add(i)).velocity[m]
                * (*bodies.add(i)).mass / SOLAR_MASS;
        }
    }
}

unsafe fn output_Energy(bodies: *mut body) {
    let mut energy = 0.;
    for i in 0..BODIES_COUNT {
        energy += 0.5 * (*bodies.add(i)).mass * (
            (*bodies.add(i)).velocity[0] * (*bodies.add(i)).velocity[0]
          + (*bodies.add(i)).velocity[1] * (*bodies.add(i)).velocity[1]
          + (*bodies.add(i)).velocity[2] * (*bodies.add(i)).velocity[2]);

        for j in i+1..BODIES_COUNT {
            let mut position_Delta =
                [mem::MaybeUninit::<f64>::uninit(); 3];
            for m in 0..3 {
                position_Delta[m].as_mut_ptr().write(
                    (*bodies.add(i)).position[m]
                  - (*bodies.add(j)).position[m]
                );
            }
            let position_Delta: [f64; 3] =
                mem::transmute(position_Delta);

            energy -= (*bodies.add(i)).mass
                    * (*bodies.add(j)).mass
                    / f64::sqrt(
                        position_Delta[0] * position_Delta[0]
                      + position_Delta[1] * position_Delta[1]
                      + position_Delta[2] * position_Delta[2]
                    );
        }
    }
    println!("{:.9}", energy);
}

unsafe fn advance(bodies: *mut body) {
    const INTERACTIONS_COUNT: usize =
        BODIES_COUNT * (BODIES_COUNT - 1) / 2;
    const ROUNDED_INTERACTIONS_COUNT: usize =
        INTERACTIONS_COUNT + INTERACTIONS_COUNT % 2;

    #[repr(align(16))]
    #[derive(Copy, Clone)]
    struct Align16([f64; ROUNDED_INTERACTIONS_COUNT]);

    static mut position_Deltas: [Align16; 3] =
        [Align16([0.; ROUNDED_INTERACTIONS_COUNT]); 3];
    static mut magnitudes: Align16 =
        Align16([0.; ROUNDED_INTERACTIONS_COUNT]);

    // Compute position deltas between each pair of bodies
    {
        let mut k = 0;
        for i in 0..BODIES_COUNT - 1 {
            for j in i+1..BODIES_COUNT {
                for m in 0..3 {
                    position_Deltas[m].0[k] =
                        (*bodies.add(i)).position[m]
                      - (*bodies.add(j)).position[m];
                }
                k += 1;
            }
        }
    }

    // Compute magnitudes using NEON SIMD
    for i in 0..ROUNDED_INTERACTIONS_COUNT / 2 {
        let mut position_Delta =
            [mem::MaybeUninit::<float64x2_t>::uninit(); 3];
        for m in 0..3 {
            position_Delta[m].as_mut_ptr().write(
                *(&position_Deltas[m].0 as *const f64
                    as *const float64x2_t).add(i)
            );
        }
        let position_Delta: [float64x2_t; 3] =
            mem::transmute(position_Delta);

        // distance² = Δx² + Δy² + Δz²
        let distance_Squared: float64x2_t = vaddq_f64(
            vaddq_f64(
                vmulq_f64(position_Delta[0], position_Delta[0]),
                vmulq_f64(position_Delta[1], position_Delta[1]),
            ),
            vmulq_f64(position_Delta[2], position_Delta[2]),
        );

        // Approximate 1/√distance² using NEON's native rsqrt estimate
        let mut distance_Reciprocal: float64x2_t =
            vrsqrteq_f64(distance_Squared);

        // Two Newton-Raphson refinement steps
        for _ in 0..2 {
            distance_Reciprocal = vmulq_f64(
                distance_Reciprocal,
                vrsqrtsq_f64(
                    vmulq_f64(distance_Squared, distance_Reciprocal),
                    distance_Reciprocal,
                ),
            );
        }

        // magnitude = 0.01 / distance² × (1/distance)
        (magnitudes.0.as_mut_ptr() as *mut float64x2_t)
            .add(i)
            .write(vmulq_f64(
                vdivq_f64(
                    vdupq_n_f64(0.01),
                    distance_Squared,
                ),
                distance_Reciprocal,
            ));
    }

    // Apply gravitational forces to velocities
    {
        let mut k = 0;
        for i in 0..BODIES_COUNT - 1 {
            for j in i+1..BODIES_COUNT {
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
}

fn main() {
    unsafe {
        offset_Momentum(solar_Bodies.as_mut_ptr());
        output_Energy(solar_Bodies.as_mut_ptr());

        let c = std::env::args()
            .nth(1).unwrap()
            .parse().unwrap();
        for _ in 0..c {
            advance(solar_Bodies.as_mut_ptr())
        }
        output_Energy(solar_Bodies.as_mut_ptr());
    }
}
