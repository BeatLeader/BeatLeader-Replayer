//! Random numbers of the light show.
//!
//! - [`DotNetRandom`]: System.Random, which the game seeds per index filter: those draws are part of the map and must
//!   match exactly.
//! - [`Mulberry32`] and the hashes: deterministic stand-ins for the game's injected IRandom (clock-seeded per effect
//!   instance, not reproducible from the replay), seeded like the JS player's so both players draw the same motion.

/// System.Random(seed), the legacy algorithm .NET and Mono share. The C# arithmetic is unchecked int32: a seed above
/// MSEED makes `SeedArray[55]` negative and later differences wrap before the `< 0 -> += MBIG` fix-up.
pub struct DotNetRandom {
    seed_array: [i32; 56],
    inext: usize,
    inextp: usize,
}

const MBIG: i32 = i32::MAX;
const MSEED: i32 = 161_803_398;

impl DotNetRandom {
    pub fn new(seed: i32) -> DotNetRandom {
        let subtraction = if seed == i32::MIN { i32::MAX } else { seed.abs() };
        let mut mj = MSEED.wrapping_sub(subtraction);
        let mut arr = [0i32; 56];
        arr[55] = mj;
        let mut mk = 1i32;
        for i in 1..55 {
            let ii = (21 * i) % 55;
            arr[ii] = mk;
            mk = mj.wrapping_sub(mk);
            if mk < 0 {
                mk = mk.wrapping_add(MBIG);
            }
            mj = arr[ii];
        }
        for _ in 1..5 {
            for i in 1..56 {
                arr[i] = arr[i].wrapping_sub(arr[1 + (i + 30) % 55]);
                if arr[i] < 0 {
                    arr[i] = arr[i].wrapping_add(MBIG);
                }
            }
        }
        DotNetRandom { seed_array: arr, inext: 0, inextp: 21 }
    }

    fn internal_sample(&mut self) -> i32 {
        let mut inext = self.inext + 1;
        if inext >= 56 {
            inext = 1;
        }
        let mut inextp = self.inextp + 1;
        if inextp >= 56 {
            inextp = 1;
        }
        let mut ret = self.seed_array[inext].wrapping_sub(self.seed_array[inextp]);
        if ret == MBIG {
            ret -= 1;
        }
        if ret < 0 {
            ret = ret.wrapping_add(MBIG);
        }
        self.seed_array[inext] = ret;
        self.inext = inext;
        self.inextp = inextp;
        ret
    }

    /// Random.Next(maxValue): (int)(Sample() * maxValue), Sample() = InternalSample() * (1.0 / int.MaxValue).
    pub fn next(&mut self, max_value: i32) -> i32 {
        let s = self.internal_sample() as f64 * (1.0 / MBIG as f64);
        (s * max_value as f64) as i32
    }
}

/// ShuffleExtensions.Shuffle: an insertion shuffle (not Fisher-Yates) with `rnd.Next(list.Count + 1)` per item.
pub fn dotnet_shuffle(source: &[i32], rnd: &mut DotNetRandom) -> Vec<i32> {
    let mut list: Vec<i32> = Vec::with_capacity(source.len());
    for &item in source {
        let num = rnd.next(list.len() as i32 + 1) as usize;
        if num == list.len() {
            list.push(item);
        } else {
            let moved = list[num];
            list.push(moved);
            list[num] = item;
        }
    }
    list
}

/// mulberry32 in [0, 1).
#[derive(Clone, Copy, Debug)]
pub struct Mulberry32 {
    pub state: u32,
}

impl Mulberry32 {
    pub fn new(seed: u32) -> Mulberry32 {
        Mulberry32 { state: seed }
    }

    pub fn sample(&mut self) -> f64 {
        self.state = self.state.wrapping_add(0x6d2b_79f5);
        let mut t = self.state;
        t = (t ^ (t >> 15)).wrapping_mul(t | 1);
        t ^= t.wrapping_add((t ^ (t >> 7)).wrapping_mul(t | 61));
        (t ^ (t >> 14)) as f64 / 4_294_967_296.0
    }
}

/// IRandom.Sample() values: a pcref capture's fixed value, else the stand-in stream.
#[derive(Clone, Copy, Debug)]
pub enum Draws {
    Fixed(f64),
    Stream(Mulberry32),
}

impl Draws {
    pub fn sample(&mut self) -> f64 {
        match self {
            Draws::Fixed(p) => *p,
            Draws::Stream(m) => m.sample(),
        }
    }
}

/// JS `Math.round` (ties toward +infinity).
pub fn js_round(x: f64) -> f64 {
    (x + 0.5).floor()
}

/// The laser effects' per-event stream, seeded by the effect id and the event's millisecond.
pub fn laser_draws(fixed: Option<f32>, rot_id: i32, t: f64) -> Draws {
    match fixed {
        Some(p) => Draws::Fixed(p as f64),
        None => {
            let a = (rot_id.wrapping_add(1) as u32).wrapping_mul(0x9e37_79b9);
            let b = js_round(t * 1000.0) as i64 as i32 as u32;
            Draws::Stream(Mulberry32::new(a ^ b))
        }
    }
}

/// LightPairSinMoveEventEffect's per-event-frame GetRange(0, 2π): a hash of the event time and the effect, so both
/// sides of a pair draw the same value and the pairs draw independently.
pub fn sin_move_rand(fixed: Option<f32>, t: f64, pair_id: i32) -> f64 {
    if let Some(p) = fixed {
        return p as f64 * std::f64::consts::PI * 2.0;
    }
    let x = (t * 12.9898 + (pair_id as f64 + 1.0) * 78.233).sin() * 43758.5453;
    (x - x.floor()) * std::f64::consts::PI * 2.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dotnet_random_known_values() {
        // .NET Framework / Mono values
        let mut r = DotNetRandom::new(0);
        let v: Vec<i32> = (0..5).map(|_| r.next(100)).collect();
        assert_eq!(v, vec![72, 81, 76, 55, 20]);
        let mut r = DotNetRandom::new(1);
        let v: Vec<i32> = (0..3).map(|_| r.next(100)).collect();
        assert_eq!(v, vec![24, 11, 46]);
        // a seed past MSEED, verified against .NET
        let mut r = DotNetRandom::new(-1_573_230_386);
        let v: Vec<i32> = (1..=12).map(|m| r.next(m)).collect();
        assert_eq!(v, vec![0, 1, 2, 2, 4, 1, 1, 1, 2, 9, 1, 4]);
    }

    #[test]
    fn shuffle_is_a_permutation() {
        let src: Vec<i32> = (0..20).collect();
        let mut out = dotnet_shuffle(&src, &mut DotNetRandom::new(7));
        out.sort();
        assert_eq!(out, src);
    }

    #[test]
    fn mulberry_matches_js() {
        // mulberry32(1)() in JS
        let mut m = Mulberry32::new(1);
        assert!((m.sample() - 0.627_073_940_588_161_3).abs() < 1e-15);
    }
}
