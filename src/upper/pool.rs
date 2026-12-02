use std::collections::HashMap;

use num_traits::Zero;

use crate::model::bound::{Fraction, UpperBound};
use crate::model::fm::LinearConstraint;
use crate::model::word::{DominanceBox, PeriodicSchedule, repair_word};

/// Density bound `5/6` defining the domain `D_3`.
pub fn density_bound() -> Fraction {
    Fraction::new(5, 6)
}

/// Coordinate suprema over `D_3 = { d_1 >= d_2 >= d_3 > 0, d_1 + d_2 + d_3 <= 5/6 }`.
pub fn domain_caps() -> [Fraction; 3] {
    [
        Fraction::new(5, 6),
        Fraction::new(5, 12),
        Fraction::new(5, 18),
    ]
}

/// Caps each coordinate bound at the supremum of `d_c` over `D_3` so that two boxes covering the
/// exact same subset of `D_3` share the same key.
///
/// Over `D_3`, `d_3 > 0` implies `d_1 < 5/6` and `d_2 < 5/12` strictly, so both `< 5/6` and
/// `<= 5/6` (resp. `< 5/12` and `<= 5/12`) are identically true on `D_3` and collapse to the same
/// cap. In contrast, `d_3 = 5/18` is attained at `(5/18, 5/18, 5/18)`, so `< 5/18` and `<= 5/18`
/// remain distinct.
pub fn cap_box_for_domain(bounds: DominanceBox) -> DominanceBox {
    let caps = domain_caps();
    [0, 1, 2].map(|c| {
        let cap_hit = if c < 2 {
            bounds[c].value >= caps[c]
        } else {
            bounds[c].value > caps[c]
        };
        if cap_hit {
            UpperBound::inclusive(caps[c])
        } else {
            bounds[c]
        }
    })
}

/// Candidate periodic schedule in the inclusion-maximal pool.
#[derive(Debug, Clone)]
pub struct PoolItem {
    pub schedule: PeriodicSchedule,
    pub capped: DominanceBox,
}

/// Inclusion-maximal dominance boxes over `D_3` extracted from a candidate word list.
pub struct Pool {
    pub items: Vec<PoolItem>,
    pub distinct_in_domain: usize,
}

pub fn build_pool(words: &[String]) -> Result<Pool, String> {
    let mut by_key: HashMap<DominanceBox, PeriodicSchedule> = HashMap::new();
    for raw in words {
        let canonical = repair_word(raw)?;
        let sched = PeriodicSchedule::from_word(&canonical)?;
        let k = cap_box_for_domain(sched.density_bounds);
        match by_key.get_mut(&k) {
            None => {
                by_key.insert(k, sched);
            }
            Some(cur) => {
                if (sched.word.len(), &sched.word) < (cur.word.len(), &cur.word) {
                    *cur = sched;
                }
            }
        }
    }

    let distinct_in_domain = by_key.len();
    // Sorting keys lexicographically descending guarantees any dominating box appears earlier.
    let mut keys: Vec<DominanceBox> = by_key.keys().copied().collect();
    keys.sort_by(|a, b| b.cmp(a));

    let mut maximal: Vec<DominanceBox> = Vec::new();
    for k in keys {
        let dominated = maximal
            .iter()
            .any(|o| k[0] <= o[0] && k[1] <= o[1] && k[2] <= o[2]);
        if !dominated {
            maximal.push(k);
        }
    }

    let items = maximal
        .into_iter()
        .map(|k| {
            let schedule = by_key.remove(&k).unwrap();
            PoolItem {
                schedule,
                capped: k,
            }
        })
        .collect();

    Ok(Pool {
        items,
        distinct_in_domain,
    })
}

/// One-dimensional element in a threshold arrangement: either a single point or a bounded open
/// interval.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AxisElem {
    Point(Fraction),
    Open(Fraction, Fraction),
}

impl AxisElem {
    pub fn lo(self) -> Fraction {
        match self {
            AxisElem::Point(a) | AxisElem::Open(a, _) => a,
        }
    }

    pub fn hi(self) -> Fraction {
        match self {
            AxisElem::Point(a) | AxisElem::Open(_, a) => a,
        }
    }

    /// Returns true iff every value in this element satisfies `bnd`.
    pub fn is_dominated_by(self, bnd: UpperBound) -> bool {
        match self {
            AxisElem::Point(a) => bnd.satisfies(a),
            // Every x in (a, b) satisfies x < v (or x <= v) iff b <= v.
            AxisElem::Open(_, b) => b <= bnd.value,
        }
    }

    /// Appends the linear inequalities confining coordinate `coord` to this element.
    pub fn push_constraints(self, coord: usize, cons: &mut Vec<LinearConstraint>) {
        let zero = Fraction::zero();
        let mut pos = [zero; 3];
        let mut neg = [zero; 3];
        pos[coord] = Fraction::from_integer(1);
        neg[coord] = Fraction::from_integer(-1);
        match self {
            AxisElem::Point(a) => {
                cons.push(LinearConstraint::le(pos, a));
                cons.push(LinearConstraint::le(neg, -a));
            }
            AxisElem::Open(a, b) => {
                cons.push(LinearConstraint::lt(neg, -a));
                cons.push(LinearConstraint::lt(pos, b));
            }
        }
    }
}

/// Bitset representing the subset of pool schedules that dominate a given point.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct BitRow {
    words: Vec<u64>,
}

impl BitRow {
    pub fn new(num_cols: usize) -> Self {
        Self {
            words: vec![0; num_cols.div_ceil(64)],
        }
    }

    pub fn set(&mut self, idx: usize) {
        self.words[idx / 64] |= 1u64 << (idx % 64);
    }

    pub fn is_empty(&self) -> bool {
        self.words.iter().all(|&w| w == 0)
    }

    pub fn count_ones(&self) -> u32 {
        self.words.iter().map(|w| w.count_ones()).sum()
    }

    pub fn is_subset_of(&self, other: &Self) -> bool {
        self.words
            .iter()
            .zip(&other.words)
            .all(|(&a, &b)| (a & !b) == 0)
    }

    pub fn iter_ones(&self) -> impl Iterator<Item = usize> + '_ {
        self.words.iter().enumerate().flat_map(|(wi, &w)| {
            let mut bits = w;
            let base = wi * 64;
            std::iter::from_fn(move || {
                if bits == 0 {
                    None
                } else {
                    let tz = bits.trailing_zeros() as usize;
                    bits &= bits - 1;
                    Some(base + tz)
                }
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::upper::enumerate::enumerate_boxes;

    #[test]
    fn pool_len_12_has_55_maximal_boxes() {
        let words = enumerate_boxes(12);
        let pool = build_pool(&words).unwrap();
        assert_eq!(pool.items.len(), 55);
    }

    #[test]
    fn cap_box_collapses_unattained_d1_d2_suprema_only() {
        let b_strict = [
            UpperBound::strict(Fraction::new(5, 6)),
            UpperBound::strict(Fraction::new(5, 12)),
            UpperBound::strict(Fraction::new(5, 18)),
        ];
        let b_incl = [
            UpperBound::inclusive(Fraction::new(5, 6)),
            UpperBound::inclusive(Fraction::new(5, 12)),
            UpperBound::inclusive(Fraction::new(5, 18)),
        ];
        let c_strict = cap_box_for_domain(b_strict);
        let c_incl = cap_box_for_domain(b_incl);
        // d_1 = 5/6 and d_2 = 5/12 are never attained in D_3, so < and <= share a key.
        assert_eq!(c_strict[0], c_incl[0]);
        assert_eq!(c_strict[1], c_incl[1]);
        // d_3 = 5/18 is attained at (5/18, 5/18, 5/18), so < and <= stay distinct.
        assert_ne!(c_strict[2], c_incl[2]);
    }
}
