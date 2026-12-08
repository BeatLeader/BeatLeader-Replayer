use super::super::rng::{dotnet_shuffle, DotNetRandom};
use bsr_format::beatmap::IndexFilter;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct FilterEntry {
    pub element: i32,
    pub duration_order: i32,
    pub distribution_order: i32,
}

#[derive(Clone, Debug)]
pub(crate) struct Filter {
    pub entries: Vec<FilterEntry>,
    pub count: i32,
    pub visible_count: i32,
    pub limits_duration: bool,
    pub limits_distribution: bool,
}

/// Mathf.CeilToInt of a float division.
pub(super) fn ceil_div(a: i32, b: i32) -> i32 {
    ((a as f32) / (b as f32)).ceil() as i32
}

/// IndexFilterConverter.Convert + the IndexFilter enumeration
pub(crate) fn build_filter(f: &IndexFilter, group_size: i32) -> Option<Filter> {
    if group_size <= 0 {
        return None;
    }
    let chunk_size = if f.chunks == 0 {
        1
    } else {
        ceil_div(group_size, f.chunks)
    };
    if chunk_size <= 0 {
        return None;
    }
    let num2 = ceil_div(group_size, chunk_size);
    let (p, t) = (f.param0, f.param1);
    let (start, step, count) = match f.kind {
        // Division (for p 0 the game divides by zero: max(p, 1) here)
        1 => {
            let section = ceil_div(num2, p.max(1));
            let (start, end) = if f.reversed {
                let s = num2 - section * t - 1;
                (s, (s - section + 1).max(0))
            } else {
                let s = section * t;
                (s, (num2 - 1).min(s + section - 1))
            };
            (
                start,
                if end - start >= 0 { 1 } else { -1 },
                (end - start).abs() + 1,
            )
        }
        // StepAndOffset
        2 => {
            let span = num2 - p;
            if span <= 0 {
                return None;
            }
            let count = if t == 0 { 1 } else { ceil_div(span, t) };
            if f.reversed {
                (num2 - 1 - p, -t, count)
            } else {
                (p, t, count)
            }
        }
        _ => return None,
    };
    // Mathf.CeilToInt((float)_count * limit) in float (5 x 0.8f is exactly 4)
    let visible_count = if f.limit == 0.0 || f.limit == 1.0 {
        count
    } else {
        (count as f32 * f.limit).ceil() as i32
    };
    let limits_duration = f.limit_also_affects & 1 != 0;
    let limits_distribution = f.limit_also_affects & 2 != 0;
    let mut values: Vec<i32> = (0..count).map(|i| start + i * step).collect();
    if f.random != 0 && f.random & 1 == 0 {
        values = dotnet_shuffle(&values, &mut DotNetRandom::new(f.seed));
    }
    // order indices with -1 tombstones (PickRandomElementsWithTombstone / TakeWithTombstone)
    let orders: Vec<i32> = if visible_count <= 0 {
        (0..count).collect()
    } else if f.random & 2 != 0 {
        let mut rnd = DotNetRandom::new(f.seed);
        let mut picked = 0;
        (0..count)
            .map(|index| {
                if rnd.next(count - index) < visible_count - picked {
                    picked += 1;
                    index
                } else {
                    -1
                }
            })
            .collect()
    } else {
        (0..count)
            .map(|i| if i < visible_count { i } else { -1 })
            .collect()
    };
    let mut entries = Vec::new();
    let mut limited = 0;
    for i in 0..count as usize {
        if orders[i] == -1 {
            continue;
        }
        let base = values[i];
        let index = orders[i];
        for lc in 0..chunk_size {
            let el = base * chunk_size + lc;
            if el >= group_size {
                break;
            }
            entries.push(FilterEntry {
                element: el,
                duration_order: if limits_duration { limited } else { index },
                distribution_order: if limits_distribution { limited } else { index },
            });
        }
        limited += 1;
    }
    Some(Filter {
        entries,
        count,
        visible_count,
        limits_duration,
        limits_distribution,
    })
}
