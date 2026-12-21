//! Where Java 26.3 puts each advancement on its tab (`TreeNodePosition`, a
//! Reingold–Tilford tree laid out left to right) and which ones a player
//! sees (`AdvancementVisibilityEvaluator`).
//!
//! Java keeps a node's children in an identity-hashed set, so the order of
//! siblings, and the tree's shape with it, changes each time the game
//! starts. Here siblings always follow the order of their keys.

use voxelcraft::advancement::{AdvancementId, PerTree, all, per_tree};
use voxelcraft::datapack::active::View;

/// The tabs in the order the screen shows them: the story's. Java's order
/// follows a hash set and changes as a player's visible advancements grow.
const ROOTS: [&str; 5] = ["story/root", "nether/root", "end/root", "adventure/root", "husbandry/root"];

/// The tabs: the built-in roots in the story's order, then data packs'
/// roots with a display, by key.
pub fn roots() -> impl Iterator<Item = AdvancementId> {
    let tree = all();
    let main = ROOTS.map(|key| tree.by_key(key));
    let extra = (0..tree.len() as u16).map(AdvancementId).filter(move |id| {
        let a = &tree[id.0 as usize];
        a.parent.is_none() && a.icon.is_some() && !ROOTS.contains(&a.key.as_str())
    });
    main.into_iter().flatten().chain(extra)
}

pub fn root(mut id: AdvancementId) -> AdvancementId {
    let tree = all();
    while let Some(parent) = tree[id.0 as usize].parent {
        id = parent;
    }
    id
}

/// Build the layout and its child indices from the same tree. No second
/// global lookup can substitute another install during the calculation.
struct Branches {
    children: Vec<Vec<usize>>,
    roots: Vec<usize>,
    hidden: Vec<bool>,
    places: Vec<(f32, f32)>,
}

fn branches() -> View<Branches> {
    static BRANCHES: PerTree<Branches> = PerTree::new();
    per_tree(&BRANCHES, |tree| {
        let parents: Vec<_> = tree.iter().map(|a| a.parent.map(|p| p.0 as usize)).collect();
        let mut children = vec![Vec::new(); tree.len()];
        let mut roots = Vec::new();
        for (i, parent) in parents.iter().enumerate() {
            match parent {
                Some(p) => children[*p].push(i),
                None => roots.push(i),
            }
        }
        let places = Layout::run(&parents, &children);
        Branches { children, roots, hidden: tree.iter().map(|a| a.hidden).collect(), places }
    })
}

/// An advancement's column (depth) and row on its tab.
pub fn position(id: AdvancementId) -> (f32, f32) {
    branches().places[id.0 as usize]
}

/// Buchheim's linear-time tree layout, with Java's unit spacing. `row` is
/// the coordinate across the tree; nodes are indices.
struct Layout<'a> {
    parent: &'a [Option<usize>],
    children: &'a [Vec<usize>],
    row: Vec<f32>,
    modifier: Vec<f32>,
    change: Vec<f32>,
    shift: Vec<f32>,
    thread: Vec<Option<usize>>,
    ancestor: Vec<usize>,
    /// A node's place among its siblings.
    nth: Vec<usize>,
}

impl<'a> Layout<'a> {
    fn run(parent: &'a [Option<usize>], children: &'a [Vec<usize>]) -> Vec<(f32, f32)> {
        let n = parent.len();
        let mut nth = vec![0; n];
        for siblings in children {
            for (i, &c) in siblings.iter().enumerate() {
                nth[c] = i;
            }
        }
        let mut l = Layout {
            parent,
            children,
            row: vec![0.0; n],
            modifier: vec![0.0; n],
            change: vec![0.0; n],
            shift: vec![0.0; n],
            thread: vec![None; n],
            ancestor: (0..n).collect(),
            nth,
        };
        let mut out = vec![(0.0, 0.0); n];
        for root in (0..n).filter(|&i| parent[i].is_none()) {
            l.place(root);
            l.settle(root, 0.0, 0, &mut out);
            // The topmost row of each tree is row 0.
            let top = l.subtree(root).into_iter().map(|i| out[i].1).fold(l.row[root], f32::min);
            if top < 0.0 {
                for i in l.subtree(root) {
                    out[i].1 -= top;
                }
            }
        }
        out
    }

    fn subtree(&self, root: usize) -> Vec<usize> {
        let mut out = vec![root];
        let mut next = 0;
        while let Some(&i) = out.get(next) {
            out.extend(&self.children[i]);
            next += 1;
        }
        out
    }

    fn previous(&self, i: usize) -> Option<usize> {
        self.nth[i].checked_sub(1).map(|k| self.children[self.parent[i].expect("a sibling's parent")][k])
    }

    /// The next node down a subtree's upper or lower edge.
    fn upper(&self, i: usize) -> Option<usize> {
        self.thread[i].or_else(|| self.children[i].first().copied())
    }

    fn lower(&self, i: usize) -> Option<usize> {
        self.thread[i].or_else(|| self.children[i].last().copied())
    }

    fn place(&mut self, i: usize) {
        let children = self.children;
        let after = self.previous(i).map(|p| self.row[p] + 1.0);
        let (Some(&first), Some(&last)) = (children[i].first(), children[i].last()) else {
            self.row[i] = after.unwrap_or(0.0);
            return;
        };
        let mut default = first;
        for &c in &children[i] {
            self.place(c);
            default = self.apportion(c, default);
        }
        let (mut shift, mut change) = (0.0, 0.0);
        for &c in children[i].iter().rev() {
            self.row[c] += shift;
            self.modifier[c] += shift;
            change += self.change[c];
            shift += self.shift[c] + change;
        }
        let middle = (self.row[first] + self.row[last]) / 2.0;
        self.row[i] = after.unwrap_or(middle);
        if after.is_some() {
            self.modifier[i] = self.row[i] - middle;
        }
    }

    /// Moves `i`'s subtree clear of the siblings before it.
    fn apportion(&mut self, i: usize, default: usize) -> usize {
        let Some(before) = self.previous(i) else { return default };
        let siblings = &self.children[self.parent[i].expect("a sibling's parent")];
        // Inner and outer edges of this subtree and of the ones before it.
        let (mut inner, mut outer, mut their_inner, mut their_outer) = (i, i, before, siblings[0]);
        let m = &self.modifier;
        let (mut inner_sum, mut outer_sum) = (m[inner], m[outer]);
        let (mut their_inner_sum, mut their_outer_sum) = (m[their_inner], m[their_outer]);
        while let (Some(a), Some(b)) = (self.lower(their_inner), self.upper(inner)) {
            their_inner = a;
            inner = b;
            their_outer = self.upper(their_outer).expect("as deep as the inner edge");
            outer = self.lower(outer).expect("as deep as the inner edge");
            self.ancestor[outer] = i;
            let gap = self.row[their_inner] + their_inner_sum - (self.row[inner] + inner_sum) + 1.0;
            if gap > 0.0 {
                let from = self.ancestor[their_inner];
                let from = if siblings.contains(&from) { from } else { default };
                self.move_subtree(from, i, gap);
                inner_sum += gap;
                outer_sum += gap;
            }
            their_inner_sum += self.modifier[their_inner];
            inner_sum += self.modifier[inner];
            their_outer_sum += self.modifier[their_outer];
            outer_sum += self.modifier[outer];
        }
        if let (Some(next), None) = (self.lower(their_inner), self.lower(outer)) {
            self.thread[outer] = Some(next);
            self.modifier[outer] += their_inner_sum - outer_sum;
            return default;
        }
        if let (Some(next), None) = (self.upper(inner), self.upper(their_outer)) {
            self.thread[their_outer] = Some(next);
            self.modifier[their_outer] += inner_sum - their_outer_sum;
        }
        i
    }

    fn move_subtree(&mut self, from: usize, to: usize, by: f32) {
        let between = self.nth[to] as f32 - self.nth[from] as f32;
        if between != 0.0 {
            self.change[to] -= by / between;
            self.change[from] += by / between;
        }
        self.shift[to] += by;
        self.row[to] += by;
        self.modifier[to] += by;
    }

    fn settle(&self, i: usize, sum: f32, depth: usize, out: &mut [(f32, f32)]) {
        out[i] = (depth as f32, self.row[i] + sum);
        for &c in &self.children[i] {
            self.settle(c, sum + self.modifier[i], depth + 1, out);
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Rule {
    Show,
    Hide,
    NoChange,
}

/// Which advancements a player with these `done` sees: every one done or
/// with something done after it, and unfinished ones up to two steps past
/// a finished one unless a hidden one is between.
pub fn visible(done: impl Fn(AdvancementId) -> bool) -> Vec<bool> {
    fn walk(
        branches: &Branches,
        i: usize,
        above: [Rule; 2],
        done: &dyn Fn(AdvancementId) -> bool,
        out: &mut [bool],
    ) -> bool {
        let id = AdvancementId(i as u16);
        let mut any = done(id);
        let own = match any {
            true => Rule::Show,
            false if branches.hidden[i] => Rule::Hide,
            false => Rule::NoChange,
        };
        for &c in &branches.children[i] {
            any |= walk(branches, c, [own, above[0]], done, out);
        }
        let nearest = [own, above[0], above[1]].into_iter().find(|r| *r != Rule::NoChange);
        out[i] = any || nearest == Some(Rule::Show);
        any
    }
    let branches = branches();
    let mut out = vec![false; branches.children.len()];
    for &i in &branches.roots {
        walk(&branches, i, [Rule::NoChange; 2], &done, &mut out);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use voxelcraft::advancement::{by_key, get};

    fn ids() -> impl Iterator<Item = AdvancementId> {
        (0..all().len() as u16).map(AdvancementId)
    }

    fn layout(parents: &[Option<usize>]) -> Vec<(f32, f32)> {
        let mut children = vec![Vec::new(); parents.len()];
        for (i, p) in parents.iter().enumerate() {
            if let Some(p) = *p {
                children[p].push(i);
            }
        }
        Layout::run(parents, &children)
    }

    #[test]
    fn small_trees_are_laid_out_by_hand_worked_rows() {
        // A parent sits halfway down its children.
        assert_eq!(layout(&[None, Some(0), Some(0)]), [(0.0, 0.5), (1.0, 0.0), (1.0, 1.0)]);
        // 0 -> 1, 2; 1 -> 3, 4; 2 -> 5, 6: the second pair clears the first.
        let t = layout(&[None, Some(0), Some(0), Some(1), Some(1), Some(2), Some(2)]);
        assert_eq!(t[3..].iter().map(|p| p.1).collect::<Vec<_>>(), [0.0, 1.0, 2.0, 3.0]);
        assert_eq!((t[0].1, t[1].1, t[2].1), (1.5, 0.5, 2.5));
        // A childless first sibling of a wide one: the rows start at 0.
        let t = layout(&[None, Some(0), Some(0), Some(2), Some(2), Some(2)]);
        assert_eq!(t.iter().map(|p| p.1).fold(f32::MAX, f32::min), 0.0);
        assert_eq!(t[2].1, t[4].1);
    }

    #[test]
    fn every_tab_is_laid_out_without_overlaps() {
        for a in ids() {
            let (x, y) = position(a);
            assert!(y >= 0.0);
            match get(a).parent {
                Some(p) => assert_eq!(x, position(p).0 + 1.0),
                None => assert_eq!(x, 0.0),
            }
            let kids = &branches().children[a.0 as usize];
            if let (Some(&f), Some(&l)) = (kids.first(), kids.last()) {
                let at = |i: usize| position(AdvancementId(i as u16)).1;
                assert!((y - (at(f) + at(l)) / 2.0).abs() < 1e-3, "{} sits midway", get(a).key);
            }
            for b in ids().filter(|&b| b > a && root(a) == root(b) && position(b).0 == x) {
                assert!((position(b).1 - y).abs() > 0.999, "{} and {}", get(a).key, get(b).key);
            }
        }
        assert_eq!(roots().count(), ids().filter(|&a| get(a).parent.is_none()).count());
    }

    #[test]
    fn unfinished_advancements_show_two_steps_ahead() {
        let id = |k| by_key(k).unwrap();
        let none = visible(|_| false);
        assert!(none.iter().all(|v| !v), "nothing shows to a new player");
        let start = visible(|a| a == id("story/root"));
        let shown = |v: &[bool], k| v[id(k).0 as usize];
        assert!(
            shown(&start, "story/root") && shown(&start, "story/mine_stone") && shown(&start, "story/upgrade_tools")
        );
        assert!(!shown(&start, "story/smelt_iron") && !shown(&start, "nether/root"));
        // A hidden one shows only once done, and shows its ancestors.
        let hidden = ids().find(|&a| get(a).hidden && get(a).parent.is_some()).unwrap();
        let parent = get(hidden).parent.unwrap();
        assert!(!visible(|a| a == parent)[hidden.0 as usize]);
        let v = visible(|a| a == hidden);
        assert!(v[hidden.0 as usize] && v[parent.0 as usize] && v[root(hidden).0 as usize]);
    }
}
