use crate::Seed;

pub fn is_bedrock_slime_chunk(chunk_x: i32, chunk_z: i32) -> bool {
    let seed = (chunk_x as u32).wrapping_mul(0x1f1f_1f1f) ^ (chunk_z as u32);
    let mut state = [0u32; 624];
    state[0] = seed;
    for i in 1..624 {
        state[i] = (state[i - 1] ^ (state[i - 1] >> 30))
            .wrapping_mul(1812433253)
            .wrapping_add(i as u32);
    }
    for i in 0..624 {
        let y = (state[i] & 0x8000_0000) | (state[(i + 1) % 624] & 0x7fff_ffff);
        let mut next = state[(i + 397) % 624] ^ (y >> 1);
        if state[(i + 1) % 624] & 1 != 0 {
            next ^= 0x9908_b0df;
        }
        state[i] = next;
    }
    let mut y = state[0];
    y ^= y >> 11;
    y ^= (y << 7) & 0x9d2c_5680;
    y ^= (y << 15) & 0xefc6_0000;
    y ^= y >> 18;
    y % 10 == 0
}

pub fn is_slime_chunk(seed: Seed, chunk_x: i32, chunk_z: i32) -> bool {
    let mut rnd = seed.bits();
    rnd = rnd.wrapping_add((chunk_x.wrapping_mul(0x5ac0db) as i64) as u64);
    rnd = rnd.wrapping_add((chunk_x.wrapping_mul(chunk_x).wrapping_mul(0x4c1906) as i64) as u64);
    rnd = rnd.wrapping_add((chunk_z.wrapping_mul(0x5f24f) as i64) as u64);
    rnd = rnd.wrapping_add(((chunk_z.wrapping_mul(chunk_z) as i64) as u64).wrapping_mul(0x4307a7));
    rnd ^= 0x3ad8025f;
    let mask: u64 = (1u64 << 48) - 1;
    let mut state = (rnd ^ 0x5deece66d) & mask;
    state = state.wrapping_mul(0x5deece66d).wrapping_add(0xb) & mask;
    let value = (state >> 17) as i32;
    value % 10 == 0
}

#[cfg(test)]
mod tests {
    use super::{is_bedrock_slime_chunk, is_slime_chunk};
    use crate::Seed;

    #[test]
    fn dasboot_known_slime_chunks_match() {
        let seed = Seed::from_signed(1442317192);
        let expected = [(-1, -2), (-2, -2)];
        for cx in -2..=2 {
            for cz in -2..=2 {
                assert_eq!(
                    is_slime_chunk(seed, cx, cz),
                    expected.contains(&(cx, cz)),
                    "chunk ({cx}, {cz})"
                );
            }
        }
    }

    #[test]
    fn bedrock_slime_pattern_is_fixed_and_matches_reference_chunks() {
        let expected = [
            (-4, -1),
            (-4, 2),
            (-3, -2),
            (-3, -1),
            (-1, 0),
            (0, -2),
            (0, 4),
            (1, -2),
            (3, 0),
            (3, 1),
        ];
        for cx in -4..=4 {
            for cz in -4..=4 {
                assert_eq!(
                    is_bedrock_slime_chunk(cx, cz),
                    expected.contains(&(cx, cz)),
                    "chunk ({cx}, {cz})"
                );
            }
        }
        let mut count = 0;
        for cx in -64..64 {
            for cz in -64..64 {
                if is_bedrock_slime_chunk(cx, cz) {
                    count += 1;
                }
            }
        }
        assert_eq!(count, 1744);
    }

    #[test]
    fn java_slime_rule_matches_large_and_negative_coordinates() {
        let seed = Seed::from_signed(-4172144997902289642);
        let checks = [
            (-200, -50, true),
            (-200, -40, true),
            (-187, 214, false),
            (312, -488, false),
        ];
        for (cx, cz, expected) in checks {
            assert_eq!(is_slime_chunk(seed, cx, cz), expected, "chunk ({cx}, {cz})");
        }
    }
}
