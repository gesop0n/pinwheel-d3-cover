use std::collections::{BTreeSet, HashSet};
use std::time::{Duration, Instant};

use good_lp::{
    Expression, ProblemVariables, ResolutionError, Solution, SolverModel, Variable, constraint,
    highs, variable,
};
use num_traits::Zero;

use crate::model::bound::{DensityVector, Fraction};
use crate::model::fm::{LinearConstraint, fm_witness};
use crate::model::word::{DominanceBox, PeriodicSchedule, box_dominates};
use crate::upper::pool::{AxisElem, BitRow, Pool, PoolItem, build_pool, density_bound};

/// Phase of the two-stage CEGAR solver.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CegarPhase {
    /// Stage 1: minimize the number of words `k`.
    MinCount,
    /// Stage 2: at fixed cardinality `k`, minimize total word length within the maximal pool.
    MinLength,
}

/// How uncovered points ("holes") are selected on each CEGAR iteration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HoleStrategy {
    /// Scan all uncovered cells of the current cover and add all inclusion-minimal holes
    /// discovered in that sweep (default; fewest solver calls).
    Batch,
    /// Scan all uncovered cells of the current cover and add the single hardest hole
    /// (covered by the fewest candidate boxes; 1 hole/iter).
    Hardest,
    /// Return the first uncovered cell's witness (1 hole/iter).
    First,
}

/// Trace record for one iteration of the CEGAR (hole-filling) loop.
#[derive(Debug, Clone)]
pub struct CegarStep {
    pub iteration: usize,
    pub phase: CegarPhase,
    pub num_points: usize,
    pub chosen: Vec<PeriodicSchedule>,
    /// Newly added uncovered rational points on `Delta` (empty once covered).
    pub added_holes: Vec<DensityVector>,
}

/// Result of finding a minimum dominating family of words over `D_3` via CEGAR hole-filling.
pub struct MinCoverResult {
    pub pool_total_words: usize,
    pub pool: Pool,
    pub chosen: Vec<PeriodicSchedule>,
    /// All witness points ("holes") accumulated during the search.
    pub points: Vec<DensityVector>,
    pub steps: Vec<CegarStep>,
    pub stage1_iters: usize,
    pub stage2_iters: usize,
    pub stage1_elapsed: Duration,
    pub stage2_elapsed: Duration,
}

/// Exact rational search for uncovered points on the top slice
/// `Delta = { d_1 >= d_2 >= d_3 > 0, d_1 + d_2 + d_3 = 5/6 }`
/// using only the currently selected `active` dominance boxes.
///
/// Because dominance boxes are down-closed, `Delta` is covered iff all of `D_3` is covered.
/// Evaluating only the `active` boxes (typically `<= 12`) keeps the threshold grid tiny so
/// each hole query finishes in under a millisecond.
pub fn find_undominated_on_slice(
    boxes: &[DominanceBox],
    active: &[usize],
    stop_after_first: bool,
) -> Vec<DensityVector> {
    let bound = density_bound();
    let zero = Fraction::zero();
    let one = Fraction::from_integer(1);

    let mut elems: [Vec<AxisElem>; 3] = [Vec::new(), Vec::new(), Vec::new()];
    let mut ts3: Vec<Fraction> = Vec::new();

    for (c, axis_elems) in elems.iter_mut().enumerate() {
        let mut ts: BTreeSet<Fraction> = BTreeSet::new();
        for &j in active {
            if boxes[j][c].value < bound {
                ts.insert(boxes[j][c].value);
            }
        }
        ts.insert(bound);
        let ts_vec: Vec<Fraction> = ts.into_iter().collect();
        if c == 2 {
            ts3 = ts_vec.clone();
        }

        let mut e = Vec::with_capacity(2 * ts_vec.len());
        e.push(AxisElem::Open(zero, ts_vec[0]));
        for i in 0..ts_vec.len() {
            e.push(AxisElem::Point(ts_vec[i]));
            if i + 1 < ts_vec.len() {
                e.push(AxisElem::Open(ts_vec[i], ts_vec[i + 1]));
            }
        }
        *axis_elems = e;
    }

    let base = vec![
        LinearConstraint::le([-one, one, zero], zero),
        LinearConstraint::le([zero, -one, one], zero),
        LinearConstraint::lt([zero, zero, -one], zero),
        LinearConstraint::le([one, one, one], bound),
        LinearConstraint::le([-one, -one, -one], -bound),
    ];

    let idx3 = |v: Fraction| -> usize {
        let i = ts3.partition_point(|&t| t < v);
        if i < ts3.len() && ts3[i] == v {
            2 * i + 1
        } else {
            (2 * i).min(elems[2].len() - 1)
        }
    };

    let mut cons = Vec::with_capacity(base.len() + 6);
    let mut witnesses = Vec::new();

    for &e1 in &elems[0] {
        for &e2 in &elems[1] {
            if e2.lo() > e1.hi() {
                break;
            }
            let lo3 = bound - e1.hi() - e2.hi();
            let hi3 = bound - e1.lo() - e2.lo();
            if hi3 <= zero || lo3 > e2.hi() {
                continue;
            }
            let start = idx3(lo3.max(zero));
            let end = idx3(hi3);
            for i3 in start..=end {
                let e3 = elems[2][i3];
                let dominated = active.iter().any(|&j| {
                    e1.is_dominated_by(boxes[j][0])
                        && e2.is_dominated_by(boxes[j][1])
                        && e3.is_dominated_by(boxes[j][2])
                });
                if dominated {
                    continue;
                }

                cons.clear();
                cons.extend_from_slice(&base);
                e1.push_constraints(0, &mut cons);
                e2.push_constraints(1, &mut cons);
                e3.push_constraints(2, &mut cons);

                if let Some(witness) = fm_witness(&cons) {
                    witnesses.push(witness);
                    if stop_after_first {
                        return witnesses;
                    }
                }
            }
        }
    }

    witnesses
}

fn cover_row_for_point(pool: &[PoolItem], point: &DensityVector) -> BitRow {
    let mut row = BitRow::new(pool.len());
    for (i, item) in pool.iter().enumerate() {
        if box_dominates(&item.schedule.density_bounds, point) {
            row.set(i);
        }
    }
    row
}

fn select_holes(
    pool: &[PoolItem],
    raw_holes: Vec<DensityVector>,
    strategy: HoleStrategy,
) -> Result<Vec<(DensityVector, BitRow)>, String> {
    if raw_holes.is_empty() {
        return Ok(Vec::new());
    }

    let mut pairs: Vec<(DensityVector, BitRow)> = Vec::with_capacity(raw_holes.len());
    let mut seen: HashSet<BitRow> = HashSet::new();
    for p in raw_holes {
        let row = cover_row_for_point(pool, &p);
        if row.is_empty() {
            return Err(format!(
                "candidate pool does not dominate D_3: uncovered point ({}, {}, {})",
                p[0], p[1], p[2]
            ));
        }
        if seen.insert(row.clone()) {
            pairs.push((p, row));
        }
    }

    match strategy {
        HoleStrategy::First => Ok(pairs.into_iter().take(1).collect()),
        HoleStrategy::Hardest => {
            let best = pairs
                .into_iter()
                .min_by_key(|(_, r)| r.count_ones())
                .unwrap();
            Ok(vec![best])
        }
        HoleStrategy::Batch => {
            pairs.sort_by_key(|(_, r)| r.count_ones());
            let mut minimal: Vec<(DensityVector, BitRow)> = Vec::new();
            for (p, r) in pairs {
                if !minimal.iter().any(|(_, o)| o.is_subset_of(&r)) {
                    minimal.push((p, r));
                }
            }
            Ok(minimal)
        }
    }
}

/// Inserts new constraint rows while keeping the active row set inclusion-minimal
/// (dropping any existing row that is a superset of a tighter new row).
fn insert_minimal_rows(rows: &mut Vec<BitRow>, new_rows: Vec<BitRow>) {
    for r in new_rows {
        if rows.iter().any(|o| o.is_subset_of(&r)) {
            continue;
        }
        rows.retain(|o| !r.is_subset_of(o));
        rows.push(r);
    }
}

fn verify_rows(chosen: &[usize], rows: &[BitRow], stage: &str) -> Result<(), String> {
    let mut selected = vec![false; chosen.iter().copied().max().map_or(0, |m| m + 1)];
    for &idx in chosen {
        selected[idx] = true;
    }
    for (row_idx, row) in rows.iter().enumerate() {
        let covered = row.iter_ones().any(|i| i < selected.len() && selected[i]);
        if !covered {
            return Err(format!(
                "HiGHS ({stage}) rounded solution does not cover constraint row {row_idx}"
            ));
        }
    }
    Ok(())
}

/// Tests whether `rows` can be covered using exactly `k` words (pure feasibility, objective = 0).
/// Because the objective is constant, HiGHS terminates on the very first feasible integer cover
/// without spending time re-proving that `k - 1` words are infeasible.
fn try_cover_exact_count(m: usize, rows: &[BitRow], k: usize) -> Result<Option<Vec<usize>>, String> {
    if rows.is_empty() {
        return Ok(if k == 0 { Some(Vec::new()) } else { None });
    }
    if k == 0 {
        return Ok(None);
    }

    let mut vars = ProblemVariables::new();
    let x: Vec<Variable> = (0..m).map(|_| vars.add(variable().binary())).collect();
    let mut model = vars.minimise(0.0).using(highs);
    for row in rows {
        let lhs: Expression = row.iter_ones().map(|i| x[i]).sum();
        model = model.with(constraint!(lhs >= 1));
    }
    let total_words: Expression = x.iter().copied().sum();
    model = model.with(constraint!(total_words == k as f64));

    match model.solve() {
        Ok(sol) => {
            let chosen: Vec<usize> = (0..m).filter(|&i| sol.value(x[i]) > 0.5).collect();
            if chosen.len() != k {
                return Err(format!(
                    "HiGHS (stage 1 feasibility) rounded solution has {} words, expected {k}",
                    chosen.len()
                ));
            }
            verify_rows(&chosen, rows, "stage 1 feasibility")?;
            Ok(Some(chosen))
        }
        Err(ResolutionError::Infeasible) => Ok(None),
        Err(e) => Err(format!("HiGHS failed (stage 1 feasibility): {e}")),
    }
}

/// Solves for the minimum-cardinality cover of `rows`, exploiting the monotonic lower bound `lb`.
///
/// Since `rows` only grows tighter across CEGAR iterations, the minimum cover size never
/// decreases. Checking feasibility at `k == lb` first avoids re-proving `k <= lb - 1` infeasible
/// on every subsequent iteration; only when `k == lb` becomes infeasible do we re-optimize with
/// `sum(x) >= lb + 1`.
fn solve_master_count(m: usize, rows: &[BitRow], lb: usize) -> Result<Vec<usize>, String> {
    if let Some(chosen) = try_cover_exact_count(m, rows, lb)? {
        return Ok(chosen);
    }

    let mut vars = ProblemVariables::new();
    let x: Vec<Variable> = (0..m).map(|_| vars.add(variable().binary())).collect();
    let obj: Expression = x.iter().copied().sum();
    let mut model = vars.minimise(obj).using(highs);
    for row in rows {
        let lhs: Expression = row.iter_ones().map(|i| x[i]).sum();
        model = model.with(constraint!(lhs >= 1));
    }
    let total_words: Expression = x.iter().copied().sum();
    model = model.with(constraint!(total_words >= (lb + 1) as f64));

    let sol = model
        .solve()
        .map_err(|e| format!("HiGHS failed (stage 1): {e}"))?;
    let chosen: Vec<usize> = (0..m).filter(|&i| sol.value(x[i]) > 0.5).collect();
    verify_rows(&chosen, rows, "stage 1")?;
    Ok(chosen)
}

/// Solves for a `k`-word cover of `rows` minimizing total word length within `pool`, constrained
/// to `[lb_len, ub_len]` (returns `Ok(None)` if no cover with length `<= ub_len` exists).
fn solve_master_length(
    pool: &[PoolItem],
    rows: &[BitRow],
    k: usize,
    lb_len: usize,
    ub_len: usize,
) -> Result<Option<Vec<usize>>, String> {
    if lb_len > ub_len {
        return Ok(None);
    }
    let m = pool.len();
    let mut vars = ProblemVariables::new();
    let x: Vec<Variable> = (0..m).map(|_| vars.add(variable().binary())).collect();
    let len_expr: Expression = x
        .iter()
        .enumerate()
        .map(|(i, &v)| (pool[i].schedule.word.len() as f64) * v)
        .sum();
    let mut model = vars.minimise(len_expr.clone()).using(highs);
    for row in rows {
        let lhs: Expression = row.iter_ones().map(|i| x[i]).sum();
        model = model.with(constraint!(lhs >= 1));
    }
    let total_words: Expression = x.iter().copied().sum();
    model = model.with(constraint!(total_words == k as f64));
    if lb_len > 0 {
        model = model.with(constraint!(len_expr.clone() >= lb_len as f64));
    }
    model = model.with(constraint!(len_expr <= ub_len as f64));

    match model.solve() {
        Ok(sol) => {
            let chosen: Vec<usize> = (0..m).filter(|&i| sol.value(x[i]) > 0.5).collect();
            if chosen.len() != k {
                return Err(format!(
                    "HiGHS (stage 2) rounded solution has {} words, expected {k}",
                    chosen.len()
                ));
            }
            verify_rows(&chosen, rows, "stage 2")?;
            Ok(Some(chosen))
        }
        Err(ResolutionError::Infeasible) => Ok(None),
        Err(e) => Err(format!("HiGHS failed (stage 2): {e}")),
    }
}

/// Finds a minimum dominating family of words over `D_3` via Counterexample-Guided
/// Abstraction Refinement (CEGAR / hole-filling):
///
///   1. Build the inclusion-maximal box pool over `D_3`.
///   2. Maintain a growing set of witness points ("holes") `P` on `Delta` (initially empty).
///   3. Ask HiGHS for a minimum-size cover of `P` from the pool (reusing the monotonic lower
///      bound `lb` so previously refuted sizes are never re-proved infeasible).
///   4. Ask the exact FM verifier for uncovered points on `Delta` using only the chosen boxes.
///   5. If no hole exists, the chosen cover dominates all of `D_3` and has minimum cardinality
///      (since every valid cover must cover `P`). Otherwise add the discovered holes to `P` and
///      repeat.
///   6. Stage 2 fixes cardinality `k` and repeats the hole-filling loop while minimizing total
///      word length within the maximal-box pool.
///
/// Optimality of `k` rests on HiGHS (floating-point MIP); it is not independently certified.
pub fn find_min_cover_with_strategy(
    words: &[String],
    strategy: HoleStrategy,
) -> Result<MinCoverResult, String> {
    let pool = build_pool(words)?;
    let boxes: Vec<DominanceBox> = pool
        .items
        .iter()
        .map(|it| it.schedule.density_bounds)
        .collect();
    let m = pool.items.len();
    let stop_after_first = strategy == HoleStrategy::First;

    let mut points: Vec<DensityVector> = Vec::new();
    let mut rows: Vec<BitRow> = Vec::new();
    let mut steps: Vec<CegarStep> = Vec::new();
    let mut iteration = 0usize;

    // Stage 1: minimize cardinality k.
    let t_stage1 = Instant::now();
    let mut stage1_iters = 0usize;
    let mut lb = 0usize;
    let stage1_cover = loop {
        iteration += 1;
        stage1_iters += 1;
        let chosen = solve_master_count(m, &rows, lb)?;
        lb = chosen.len();
        let chosen_scheds: Vec<PeriodicSchedule> = chosen
            .iter()
            .map(|&i| pool.items[i].schedule.clone())
            .collect();

        let raw_holes = find_undominated_on_slice(&boxes, &chosen, stop_after_first);
        let selected = select_holes(&pool.items, raw_holes, strategy)?;
        if selected.is_empty() {
            steps.push(CegarStep {
                iteration,
                phase: CegarPhase::MinCount,
                num_points: points.len(),
                chosen: chosen_scheds,
                added_holes: Vec::new(),
            });
            break chosen;
        }

        let mut added_holes = Vec::with_capacity(selected.len());
        let mut new_rows = Vec::with_capacity(selected.len());
        for (p, r) in selected {
            added_holes.push(p);
            new_rows.push(r);
        }
        steps.push(CegarStep {
            iteration,
            phase: CegarPhase::MinCount,
            num_points: points.len(),
            chosen: chosen_scheds,
            added_holes: added_holes.clone(),
        });
        points.extend(added_holes);
        insert_minimal_rows(&mut rows, new_rows);
    };

    let stage1_elapsed = t_stage1.elapsed();
    let k = stage1_cover.len();
    let stage1_len: usize = stage1_cover
        .iter()
        .map(|&i| pool.items[i].schedule.word.len())
        .sum();

    // Stage 2: tie-break by shortest total word length at cardinality k, bounded above by
    // `stage1_len - 1` (if no strictly shorter cover exists, `stage1_cover` is already optimal).
    let t_stage2 = Instant::now();
    let mut stage2_iters = 0usize;
    let mut lb_len = 0usize;
    let ub_len = stage1_len.saturating_sub(1);
    let mut chosen_idx = loop {
        iteration += 1;
        stage2_iters += 1;
        let Some(chosen) = solve_master_length(&pool.items, &rows, k, lb_len, ub_len)? else {
            let chosen_scheds: Vec<PeriodicSchedule> = stage1_cover
                .iter()
                .map(|&i| pool.items[i].schedule.clone())
                .collect();
            steps.push(CegarStep {
                iteration,
                phase: CegarPhase::MinLength,
                num_points: points.len(),
                chosen: chosen_scheds,
                added_holes: Vec::new(),
            });
            break stage1_cover;
        };
        lb_len = chosen.iter().map(|&i| pool.items[i].schedule.word.len()).sum();
        let chosen_scheds: Vec<PeriodicSchedule> = chosen
            .iter()
            .map(|&i| pool.items[i].schedule.clone())
            .collect();

        let raw_holes = find_undominated_on_slice(&boxes, &chosen, stop_after_first);
        let selected = select_holes(&pool.items, raw_holes, strategy)?;
        if selected.is_empty() {
            steps.push(CegarStep {
                iteration,
                phase: CegarPhase::MinLength,
                num_points: points.len(),
                chosen: chosen_scheds,
                added_holes: Vec::new(),
            });
            break chosen;
        }

        let mut added_holes = Vec::with_capacity(selected.len());
        let mut new_rows = Vec::with_capacity(selected.len());
        for (p, r) in selected {
            added_holes.push(p);
            new_rows.push(r);
        }
        steps.push(CegarStep {
            iteration,
            phase: CegarPhase::MinLength,
            num_points: points.len(),
            chosen: chosen_scheds,
            added_holes: added_holes.clone(),
        });
        points.extend(added_holes);
        insert_minimal_rows(&mut rows, new_rows);
    };

    let stage2_elapsed = t_stage2.elapsed();

    chosen_idx.sort_by(|&i, &j| {
        pool.items[j]
            .schedule
            .word
            .len()
            .cmp(&pool.items[i].schedule.word.len())
            .then_with(|| pool.items[i].schedule.word.cmp(&pool.items[j].schedule.word))
    });
    let chosen = chosen_idx
        .into_iter()
        .map(|i| pool.items[i].schedule.clone())
        .collect();

    Ok(MinCoverResult {
        pool_total_words: words.len(),
        pool,
        chosen,
        points,
        steps,
        stage1_iters,
        stage2_iters,
        stage1_elapsed,
        stage2_elapsed,
    })
}

/// Runs the default CEGAR minimum-cover search (`HoleStrategy::Batch`).
pub fn find_min_cover(words: &[String]) -> Result<MinCoverResult, String> {
    find_min_cover_with_strategy(words, HoleStrategy::Batch)
}

/// Formats schedules in the paper's certificate format (`WORD,b1,b2,b3`).
pub fn format_certificate(schedules: &[PeriodicSchedule], header_comment: &str) -> String {
    let mut out = String::new();
    out.push_str("# ");
    out.push_str(header_comment);
    out.push('\n');
    for sched in schedules {
        out.push_str(&sched.to_string());
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::upper::enumerate::enumerate_boxes;
    use crate::upper::verify::verify_certificate;

    #[test]
    fn min_cover_len_12_is_12_words() {
        let words = enumerate_boxes(12);
        for strategy in [
            HoleStrategy::Batch,
            HoleStrategy::Hardest,
            HoleStrategy::First,
        ] {
            let res = find_min_cover_with_strategy(&words, strategy).unwrap();
            assert_eq!(res.pool.items.len(), 55);
            assert_eq!(res.chosen.len(), 12, "strategy = {strategy:?}");
            assert!(res.chosen.iter().all(|s| s.word.len() <= 12));
            let total_len: usize = res.chosen.iter().map(|s| s.word.len()).sum();
            assert_eq!(total_len, 114, "strategy = {strategy:?}");
            let report = verify_certificate(&res.chosen).unwrap();
            assert!(report.redundant_words().is_empty());
        }
    }
}
