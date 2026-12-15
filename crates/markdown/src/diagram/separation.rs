//! Places values on a line as near where each wants to be as constraints of the form "this one at
//! least so far after that one" let: the least weighted squared distance from the wishes, as
//! VPSC (Dwyer, Marriott and Stuckey's variable placement with separation constraints) finds it.
//! Values held together by constraints that bind make a block, which sits at its members' weighted
//! mean; blocks merge where a constraint between them would be broken, and split again where one
//! binding inside a block pulls the wrong way.

use std::collections::{HashMap, HashSet};

/// `right` at least `gap` after `left`.
#[derive(Clone, Copy, Debug)]
pub(super) struct Gap {
    pub left: usize,
    pub right: usize,
    pub gap: f32,
}

/// The most times blocks split and are put back together.
const MAX_SPLITS: usize = 100;
/// What counts as broken, or as pulling the wrong way.
const SLACK: f64 = 1e-4;

/// A block: its values, and their weighted wish and weight, which put it at `wposn / weight`.
#[derive(Clone, Debug, Default)]
struct Block {
    vars: Vec<usize>,
    wposn: f64,
    weight: f64,
}

impl Block {
    fn posn(&self) -> f64 {
        if self.weight > 0.0 { self.wposn / self.weight } else { 0.0 }
    }
}

struct Solver<'a> {
    desired: &'a [f32],
    weight: &'a [f32],
    gaps: &'a [Gap],
    /// The constraints into each value and out of it.
    into: Vec<Vec<usize>>,
    out_of: Vec<Vec<usize>>,
    block_of: Vec<usize>,
    offset: Vec<f64>,
    blocks: Vec<Block>,
    active: Vec<bool>,
}

/// The values, each as near `desired` as `gaps` let, nearer for more `weight`; `None` when the
/// constraints go round in a loop (or name a value there isn't).
pub(super) fn solve(desired: &[f32], weight: &[f32], gaps: &[Gap]) -> Option<Vec<f32>> {
    let n = desired.len();
    if weight.len() != n || gaps.iter().any(|g| g.left >= n || g.right >= n || !g.gap.is_finite()) {
        return None;
    }
    let mut into = vec![Vec::new(); n];
    let mut out_of = vec![Vec::new(); n];
    for (c, g) in gaps.iter().enumerate() {
        into.get_mut(g.right)?.push(c);
        out_of.get_mut(g.left)?.push(c);
    }
    let order = in_order(n, gaps, &out_of)?;
    let mut s = Solver {
        desired,
        weight,
        gaps,
        into,
        out_of,
        block_of: (0..n).collect(),
        offset: vec![0.0; n],
        blocks: (0..n)
            .map(|v| {
                let w = f64::from(weight.get(v).copied().unwrap_or(1.0).max(1e-6));
                Block { vars: vec![v], wposn: w * f64::from(desired.get(v).copied().unwrap_or(0.0)), weight: w }
            })
            .collect(),
        active: vec![false; gaps.len()],
    };
    s.satisfy(&order);
    for _ in 0..MAX_SPLITS {
        if !s.split_wrong() {
            break;
        }
        s.satisfy(&order);
    }
    let mut x: Vec<f64> = (0..n).map(|v| s.x(v)).collect();
    // Against rounding: each value pushed on past what comes before it, in order.
    for &v in &order {
        let least = s
            .into
            .get(v)
            .into_iter()
            .flatten()
            .filter_map(|&c| gaps.get(c))
            .filter_map(|g| Some(x.get(g.left)? + f64::from(g.gap)))
            .fold(f64::MIN, f64::max);
        if let Some(xv) = x.get_mut(v)
            && least > *xv
        {
            *xv = least;
        }
    }
    Some(x.into_iter().map(|v| v as f32).collect())
}

/// The values in an order every constraint goes forward in, if there is one.
fn in_order(n: usize, gaps: &[Gap], out_of: &[Vec<usize>]) -> Option<Vec<usize>> {
    let mut waiting = vec![0usize; n];
    for g in gaps {
        *waiting.get_mut(g.right)? += 1;
    }
    let mut ready: Vec<usize> = (0..n).rev().filter(|&v| waiting.get(v) == Some(&0)).collect();
    let mut order = Vec::with_capacity(n);
    while let Some(v) = ready.pop() {
        order.push(v);
        for &c in out_of.get(v)? {
            let r = gaps.get(c)?.right;
            let w = waiting.get_mut(r)?;
            *w -= 1;
            if *w == 0 {
                ready.push(r);
            }
        }
    }
    (order.len() == n).then_some(order)
}

impl Solver<'_> {
    fn x(&self, v: usize) -> f64 {
        let b = self.block_of.get(v).and_then(|&b| self.blocks.get(b)).map_or(0.0, Block::posn);
        b + self.offset.get(v).copied().unwrap_or(0.0)
    }

    /// How far constraint `c` is broken (less than nothing when it holds with room).
    fn violation(&self, c: usize) -> f64 {
        self.gaps.get(c).map_or(f64::MIN, |g| self.x(g.left) + f64::from(g.gap) - self.x(g.right))
    }

    /// Each value's block, in order, merged with those before it as far as the constraints into it
    /// are broken.
    fn satisfy(&mut self, order: &[usize]) {
        // How many merges there had been when each block was last found whole: nothing has moved
        // since while that is still the count, so it needs no look again.
        let mut merges = 0usize;
        let mut whole_at: Vec<Option<usize>> = vec![None; self.blocks.len()];
        for &v in order {
            let mut b = self.block_of.get(v).copied().unwrap_or(v);
            if whole_at.get(b).copied().flatten() == Some(merges) {
                continue;
            }
            // Each merge takes a value from another block: no more merges than values.
            for _ in 0..self.block_of.len() {
                let worst = self
                    .blocks
                    .get(b)
                    .into_iter()
                    .flat_map(|bl| bl.vars.iter())
                    .flat_map(|&u| self.into.get(u).into_iter().flatten().copied())
                    .filter(|&c| self.gaps.get(c).and_then(|g| self.block_of.get(g.left)).is_some_and(|&lb| lb != b));
                let Some((c, _)) = worst.map(|c| (c, self.violation(c))).max_by(|a, b| a.1.total_cmp(&b.1)).filter(|w| w.1 > SLACK) else {
                    if let Some(at) = whole_at.get_mut(b) {
                        *at = Some(merges);
                    }
                    break;
                };
                b = self.merge(c);
                merges += 1;
            }
        }
    }

    /// Merges the blocks either side of constraint `c`, which then binds; the block they make.
    fn merge(&mut self, c: usize) -> usize {
        let Some(g) = self.gaps.get(c).copied() else { return 0 };
        let (Some(&bl), Some(&br)) = (self.block_of.get(g.left), self.block_of.get(g.right)) else { return 0 };
        // Where the right block's values go in the left block's frame.
        let dist = self.offset.get(g.left).copied().unwrap_or(0.0) + f64::from(g.gap) - self.offset.get(g.right).copied().unwrap_or(0.0);
        let bigger_right = self.blocks.get(br).map_or(0, |b| b.vars.len()) > self.blocks.get(bl).map_or(0, |b| b.vars.len());
        let (into, from, shift) = if bigger_right { (br, bl, -dist) } else { (bl, br, dist) };
        let moved = self.blocks.get_mut(from).map(std::mem::take).unwrap_or_default();
        for &v in &moved.vars {
            if let Some(o) = self.offset.get_mut(v) {
                *o += shift;
            }
            if let Some(b) = self.block_of.get_mut(v) {
                *b = into;
            }
        }
        if let Some(target) = self.blocks.get_mut(into) {
            target.wposn += moved.wposn - shift * moved.weight;
            target.weight += moved.weight;
            target.vars.extend(moved.vars);
        }
        if let Some(a) = self.active.get_mut(c) {
            *a = true;
        }
        into
    }

    /// Splits each block at its binding constraint that pulls the most the wrong way, if one does;
    /// `false` when none does.
    fn split_wrong(&mut self) -> bool {
        let worst: Vec<usize> = (0..self.blocks.len())
            .filter_map(|b| self.multipliers(b).into_iter().filter(|&(_, lm)| lm < -SLACK).min_by(|x, y| x.1.total_cmp(&y.1)).map(|(c, _)| c))
            .collect();
        for &c in &worst {
            self.split(c);
        }
        !worst.is_empty()
    }

    /// The binding constraints inside block `b` with their Lagrange multipliers: what holding the
    /// values on its right side where they are costs (less than nothing: they would rather move
    /// further right, and the constraint holds them back for nothing).
    fn multipliers(&self, b: usize) -> Vec<(usize, f64)> {
        let Some(block) = self.blocks.get(b) else { return Vec::new() };
        let Some(&root) = block.vars.first() else { return Vec::new() };
        if block.vars.len() < 2 {
            return Vec::new();
        }
        // Depth first over the binding constraints, which make a tree: each value with the
        // constraint to its parent, and where each is in the list.
        let mut tree: Vec<(usize, Option<usize>)> = vec![(root, None)];
        let mut place: HashMap<usize, usize> = HashMap::from([(root, 0)]);
        let mut stack = vec![root];
        while let Some(u) = stack.pop() {
            for &c in self.into.get(u).into_iter().flatten().chain(self.out_of.get(u).into_iter().flatten()) {
                if !self.active.get(c).copied().unwrap_or(false) {
                    continue;
                }
                let Some(g) = self.gaps.get(c) else { continue };
                let other = if g.left == u { g.right } else { g.left };
                if place.contains_key(&other) {
                    continue;
                }
                place.insert(other, tree.len());
                tree.push((other, Some(c)));
                stack.push(other);
            }
        }
        // Each subtree's pull, leaves first.
        let pull = |v: usize| {
            let w = f64::from(self.weight.get(v).copied().unwrap_or(1.0).max(1e-6));
            w * (self.x(v) - f64::from(self.desired.get(v).copied().unwrap_or(0.0)))
        };
        let mut sums: Vec<f64> = tree.iter().map(|&(v, _)| pull(v)).collect();
        let mut out = Vec::new();
        for k in (1..tree.len()).rev() {
            let (Some(&(v, Some(c))), Some(&s)) = (tree.get(k), sums.get(k)) else { continue };
            let Some(g) = self.gaps.get(c) else { continue };
            // The constraint's right side is this subtree, or all the rest.
            out.push((c, if g.right == v { s } else { -s }));
            let parent = if g.right == v { g.left } else { g.right };
            if let Some(&p) = place.get(&parent)
                && let Some(ps) = sums.get_mut(p)
            {
                *ps += s;
            }
        }
        out
    }

    /// Splits the block of binding constraint `c` in two there.
    fn split(&mut self, c: usize) {
        let Some(g) = self.gaps.get(c).copied() else { return };
        if let Some(a) = self.active.get_mut(c) {
            *a = false;
        }
        let Some(&b) = self.block_of.get(g.left) else { return };
        // The right side: what the binding constraints still join to its right value.
        let mut right = HashSet::from([g.right]);
        let mut stack = vec![g.right];
        while let Some(u) = stack.pop() {
            for &k in self.into.get(u).into_iter().flatten().chain(self.out_of.get(u).into_iter().flatten()) {
                if !self.active.get(k).copied().unwrap_or(false) {
                    continue;
                }
                let Some(e) = self.gaps.get(k) else { continue };
                let other = if e.left == u { e.right } else { e.left };
                if right.insert(other) {
                    stack.push(other);
                }
            }
        }
        let vars = self.blocks.get(b).map(|bl| bl.vars.clone()).unwrap_or_default();
        let (moving, staying): (Vec<usize>, Vec<usize>) = vars.into_iter().partition(|v| right.contains(v));
        let new = self.blocks.len();
        let fresh = self.block_from(moving);
        for &v in &fresh.vars {
            if let Some(bo) = self.block_of.get_mut(v) {
                *bo = new;
            }
        }
        self.blocks.push(fresh);
        let rest = self.block_from(staying);
        if let Some(slot) = self.blocks.get_mut(b) {
            *slot = rest;
        }
    }

    /// A block of `vars` at their offsets.
    fn block_from(&self, vars: Vec<usize>) -> Block {
        let (mut wposn, mut weight) = (0.0, 0.0);
        for &v in &vars {
            let w = f64::from(self.weight.get(v).copied().unwrap_or(1.0).max(1e-6));
            wposn += w * (f64::from(self.desired.get(v).copied().unwrap_or(0.0)) - self.offset.get(v).copied().unwrap_or(0.0));
            weight += w;
        }
        Block { vars, wposn, weight }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gap(left: usize, right: usize, gap: f32) -> Gap {
        Gap { left, right, gap }
    }

    fn near(a: &[f32], b: &[f32]) -> bool {
        a.len() == b.len() && a.iter().zip(b).all(|(x, y)| (x - y).abs() < 0.01)
    }

    #[test]
    fn values_free_to_stay_stay() {
        let x = solve(&[0.0, 50.0, 100.0], &[1.0; 3], &[gap(0, 1, 10.0), gap(1, 2, 10.0)]).unwrap();
        assert!(near(&x, &[0.0, 50.0, 100.0]), "{x:?}");
    }

    #[test]
    fn values_crowding_one_another_meet_halfway_by_weight() {
        let x = solve(&[0.0, 0.0], &[1.0, 1.0], &[gap(0, 1, 10.0)]).unwrap();
        assert!(near(&x, &[-5.0, 5.0]), "{x:?}");
        let x = solve(&[0.0, 0.0], &[3.0, 1.0], &[gap(0, 1, 8.0)]).unwrap();
        assert!(near(&x, &[-2.0, 6.0]), "{x:?}");
    }

    #[test]
    fn values_pressed_from_two_sides_find_the_least_cost() {
        // 1 must be 5 after 0 and after 2: both push it, and it pushes back.
        let x = solve(&[10.0, 0.0, 20.0], &[1.0, 1.0, 1.0], &[gap(0, 1, 5.0), gap(2, 1, 0.0)]).unwrap();
        assert!(x[1] >= x[0] + 5.0 - 0.01 && x[1] >= x[2] - 0.01, "{x:?}");
        let cost = |x: &[f32]| (x[0] - 10.0).powi(2) + (x[1] - 0.0).powi(2) + (x[2] - 20.0).powi(2);
        // Against a fine search of where 0 and 2 go, 1 as early as it may.
        let mut best = f32::MAX;
        for a in 0..400 {
            for b in 0..400 {
                let (x0, x2) = (a as f32 * 0.1 - 10.0, b as f32 * 0.1);
                let x1 = (x0 + 5.0).max(x2);
                best = best.min(cost(&[x0, x1, x2]));
            }
        }
        assert!(cost(&x) <= best + 0.05, "{} for {best}", cost(&x));
    }

    #[test]
    fn a_block_splits_where_a_constraint_holds_for_nothing() {
        // 1 must come after 0 but wants to be far before it, so drags 0 down; 0 pushes 2 up. All one
        // block at first, but 2 is better left alone, 20 after 0 then holding without pressing.
        let x = solve(&[0.0, -100.0, 10.0], &[1.0; 3], &[gap(0, 1, 0.0), gap(0, 2, 20.0)]).unwrap();
        assert!(near(&x, &[-50.0, -50.0, 10.0]), "{x:?}");
    }

    #[test]
    fn a_loop_of_constraints_has_no_answer() {
        assert!(solve(&[0.0, 0.0], &[1.0, 1.0], &[gap(0, 1, 1.0), gap(1, 0, 1.0)]).is_none());
    }
}
