//! v1.9 Track 8: Java 26.4's focus navigation for the gameplay screens
//! (`ContainerEventHandler.nextFocusPath`, `handleTabNavigation`,
//! `handleArrowNavigation`, `nextFocusPathInDirection` and
//! `nextFocusPathVaguelyInDirection`, with `ScreenRectangle` and
//! `ScreenDirection`'s integer geometry), over a tree the screen builds
//! when a key needs it: leaves (a slot, a button, an edit box) and groups
//! (a `SlotGroup`, a `ScrollableLayout`, the recipe book). Pure, so the
//! rules are tested here; `screen_keys` builds the trees and acts on them.

/// `ScreenDirection`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Dir {
    Up,
    Down,
    Left,
    Right,
}

impl Dir {
    fn horizontal(self) -> bool {
        matches!(self, Dir::Left | Dir::Right)
    }

    fn positive(self) -> bool {
        matches!(self, Dir::Down | Dir::Right)
    }

    fn opposite(self) -> Dir {
        match self {
            Dir::Up => Dir::Down,
            Dir::Down => Dir::Up,
            Dir::Left => Dir::Right,
            Dir::Right => Dir::Left,
        }
    }

    /// `isAfter`: further along this direction.
    fn is_after(self, a: i32, b: i32) -> bool {
        if self.positive() { a > b } else { b > a }
    }

    /// `coordinateValueComparator`: earlier in this direction first.
    fn order(self, a: i32, b: i32) -> std::cmp::Ordering {
        if self.positive() { a.cmp(&b) } else { b.cmp(&a) }
    }
}

/// `ScreenRectangle`, in GUI pixels.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }

    /// From a float rectangle as the screens lay them out (whole pixels).
    pub fn of(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self::new(x.floor() as i32, y.floor() as i32, w.round() as i32, h.round() as i32)
    }

    fn pos(self, horizontal: bool) -> i32 {
        if horizontal { self.x } else { self.y }
    }

    fn len(self, horizontal: bool) -> i32 {
        if horizontal { self.w } else { self.h }
    }

    /// `getBoundInDirection`: the last pixel on a positive side.
    fn bound(self, d: Dir) -> i32 {
        let h = d.horizontal();
        if d.positive() { self.pos(h) + self.len(h) - 1 } else { self.pos(h) }
    }

    /// `getBorder`: the one-pixel strip just outside side `d`.
    fn border(self, d: Dir) -> Rect {
        let first = self.bound(d);
        let h = d.horizontal();
        let second = self.pos(!h);
        let len = self.len(!h);
        let step = if d.positive() { 1 } else { -1 };
        if h { Rect::new(first + step, second, 1, len) } else { Rect::new(second, first + step, len, 1) }
    }

    /// `overlapsInAxis`.
    fn overlaps(self, other: Rect, horizontal: bool) -> bool {
        let (lo, hi) = if horizontal { (Dir::Left, Dir::Right) } else { (Dir::Up, Dir::Down) };
        self.bound(lo).max(other.bound(lo)) <= self.bound(hi).min(other.bound(hi))
    }

    /// `getCenterInAxis` (integer division, as Java's).
    fn center(self, horizontal: bool) -> i32 {
        let (lo, hi) = if horizontal { (Dir::Left, Dir::Right) } else { (Dir::Up, Dir::Down) };
        (self.bound(hi) + self.bound(lo)) / 2
    }

    pub fn contains(self, (x, y): (f32, f32)) -> bool {
        x >= self.x as f32 && x < (self.x + self.w) as f32 && y >= self.y as f32 && y < (self.y + self.h) as f32
    }
}

/// A focusable element or a container of them.
#[derive(Clone, Debug)]
pub(super) struct Node<T> {
    pub rect: Rect,
    /// `getTabOrderGroup`.
    pub tab: i32,
    /// `isActive() && visible`: an inactive leaf or group takes no focus.
    pub active: bool,
    pub kind: Kind<T>,
}

#[derive(Clone, Debug)]
pub(super) enum Kind<T> {
    Leaf(T),
    /// A container; `tab_inside: false` is `allowTabNavigationInside(false)`
    /// (Tab enters at its first element and leaves on the next press).
    Group {
        tab_inside: bool,
        children: Vec<Node<T>>,
    },
    /// `TabNavigationBar`: unfocused, any navigation focuses the selected
    /// tab (`selected`); Tab never moves inside it.
    Tabs {
        selected: Option<usize>,
        children: Vec<Node<T>>,
    },
}

impl<T> Node<T> {
    pub fn leaf(target: T, rect: Rect, tab: i32) -> Self {
        Node { rect, tab, active: true, kind: Kind::Leaf(target) }
    }

    pub fn inactive(mut self) -> Self {
        self.active = false;
        self
    }

    /// A `SlotGroup`: its bounds are its slots' (`updateBounds`).
    pub fn slot_group(children: Vec<Node<T>>, tab: i32) -> Self {
        let rect = bounds(&children);
        Node { rect, tab, active: true, kind: Kind::Group { tab_inside: false, children } }
    }

    pub fn group(rect: Rect, tab: i32, tab_inside: bool, children: Vec<Node<T>>) -> Self {
        Node { rect, tab, active: true, kind: Kind::Group { tab_inside, children } }
    }

    pub fn tabs(rect: Rect, tab: i32, selected: Option<usize>, children: Vec<Node<T>>) -> Self {
        Node { rect, tab, active: true, kind: Kind::Tabs { selected, children } }
    }

    fn children(&self) -> &[Node<T>] {
        match &self.kind {
            Kind::Leaf(_) => &[],
            Kind::Group { children, .. } | Kind::Tabs { children, .. } => children,
        }
    }
}

/// The smallest rectangle around every child.
fn bounds<T>(children: &[Node<T>]) -> Rect {
    let mut it = children.iter().map(|c| c.rect);
    let Some(first) = it.next() else { return Rect::new(0, 0, 0, 0) };
    let (mut l, mut t, mut r, mut b) = (first.x, first.y, first.x + first.w, first.y + first.h);
    for c in it {
        l = l.min(c.x);
        t = t.min(c.y);
        r = r.max(c.x + c.w);
        b = b.max(c.y + c.h);
    }
    Rect::new(l, t, r - l, b - t)
}

/// `FocusNavigationEvent`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Event {
    /// Forward (Tab) or back (Shift+Tab).
    Tab(bool),
    /// `ArrowNavigation` with its `previousFocus`.
    Arrow(Dir, Option<Rect>),
}

type Path = Vec<usize>;

/// Where `target` sits in `nodes`, as child indices from the top.
pub(super) fn path_to<T: PartialEq>(nodes: &[Node<T>], target: &T) -> Option<Path> {
    for (i, n) in nodes.iter().enumerate() {
        match &n.kind {
            Kind::Leaf(t) if t == target => return Some(vec![i]),
            Kind::Leaf(_) => {}
            _ => {
                if let Some(mut p) = path_to(n.children(), target) {
                    p.insert(0, i);
                    return Some(p);
                }
            }
        }
    }
    None
}

/// The leaf at `path`.
pub(super) fn at<'a, T>(nodes: &'a [Node<T>], path: &[usize]) -> Option<&'a Node<T>> {
    let (&i, rest) = path.split_first()?;
    let n = nodes.get(i)?;
    if rest.is_empty() { Some(n) } else { at(n.children(), rest) }
}

/// The target and rectangle of the leaf `target` names, if it is there.
pub(super) fn find<'a, T: PartialEq>(nodes: &'a [Node<T>], target: &T) -> Option<&'a Node<T>> {
    at(nodes, &path_to(nodes, target)?)
}

/// Every leaf, depth first.
pub(super) fn leaves<T>(nodes: &[Node<T>]) -> Vec<&Node<T>> {
    let mut out = Vec::new();
    for n in nodes {
        match n.kind {
            Kind::Leaf(_) => out.push(n),
            _ => out.extend(leaves(n.children())),
        }
    }
    out
}

/// `Screen.keyPressed`'s navigation: the next focus for `event` from
/// `focus` among `nodes` on a screen `screen` big, Tab wrapping round
/// (`clearFocus` and again) when it runs off the end.
pub(super) fn navigate<T: PartialEq + Clone>(
    nodes: &[Node<T>],
    screen: Rect,
    focus: Option<&T>,
    event: Event,
) -> Option<T> {
    let path = focus.and_then(|f| path_to(nodes, f)).unwrap_or_default();
    let mut next = container_next(nodes, screen, &path, event);
    if next.is_none() && matches!(event, Event::Tab(_)) {
        next = container_next(nodes, screen, &[], event);
    }
    match &at(nodes, &next?)?.kind {
        Kind::Leaf(t) => Some(t.clone()),
        _ => None,
    }
}

/// `ContainerEventHandler.nextFocusPath` for a container whose children are
/// `nodes`, its own rectangle `own` and focus `path` among them.
fn container_next<T>(nodes: &[Node<T>], own: Rect, path: &[usize], event: Event) -> Option<Path> {
    if let Some((&i, rest)) = path.split_first()
        && let Some(n) = nodes.get(i)
        && let Some(mut p) = node_next(n, Some(rest), event)
    {
        p.insert(0, i);
        return Some(p);
    }
    match event {
        Event::Tab(forward) => tab_next(nodes, path.first().copied(), forward),
        Event::Arrow(dir, previous) => arrow_next(nodes, own, path, dir, previous),
    }
}

/// A node's `nextFocusPath`; `focused` is the focus path inside it when it
/// is on the focus path.
fn node_next<T>(node: &Node<T>, focused: Option<&[usize]>, event: Event) -> Option<Path> {
    if !node.active {
        return None;
    }
    match &node.kind {
        // `AbstractWidget.nextFocusPath`: active, visible and not focused.
        Kind::Leaf(_) => focused.is_none().then(Vec::new),
        Kind::Group { tab_inside: false, children } if matches!(event, Event::Tab(_)) => {
            if focused.is_some() {
                None
            } else {
                container_next(children, node.rect, &[], Event::Tab(true))
            }
        }
        Kind::Group { children, .. } => container_next(children, node.rect, focused.unwrap_or(&[]), event),
        Kind::Tabs { selected, children } => {
            if focused.is_none()
                && let Some(i) = *selected
                && children.get(i).is_some_and(|c| c.active)
            {
                return Some(vec![i]);
            }
            if matches!(event, Event::Tab(_)) {
                None
            } else {
                container_next(children, node.rect, focused.unwrap_or(&[]), event)
            }
        }
    }
}

/// `handleTabNavigation`: children in tab-order groups (a stable sort, as
/// `Collections.sort` is), the next or previous one that takes focus.
fn tab_next<T>(nodes: &[Node<T>], focus: Option<usize>, forward: bool) -> Option<Path> {
    let mut sorted: Vec<usize> = (0..nodes.len()).collect();
    sorted.sort_by_key(|&i| nodes[i].tab);
    let start = match focus.and_then(|f| sorted.iter().position(|&i| i == f)) {
        Some(index) => index + usize::from(forward),
        None if forward => 0,
        None => sorted.len(),
    };
    let order: Box<dyn Iterator<Item = usize>> = if forward {
        Box::new(sorted[start..].iter().copied())
    } else {
        Box::new(sorted[..start].iter().rev().copied())
    };
    for i in order {
        if let Some(mut p) = node_next(&nodes[i], None, Event::Tab(forward)) {
            p.insert(0, i);
            return Some(p);
        }
    }
    None
}

/// `getBorderForArrowNavigation`: a container's is its focused child's.
fn border<T>(node: &Node<T>, path: &[usize], dir: Dir) -> Rect {
    match path.split_first() {
        Some((&i, rest)) if !matches!(node.kind, Kind::Leaf(_)) => match node.children().get(i) {
            Some(child) => border(child, rest, dir),
            None => node.rect.border(dir),
        },
        _ => node.rect.border(dir),
    }
}

/// `handleArrowNavigation`.
fn arrow_next<T>(nodes: &[Node<T>], own: Rect, path: &[usize], dir: Dir, previous: Option<Rect>) -> Option<Path> {
    match path.split_first() {
        None => {
            let from = previous.unwrap_or_else(|| own.border(dir.opposite()));
            in_direction(nodes, from, dir, None, Event::Arrow(dir, previous))
        }
        Some((&i, rest)) => {
            let from = border(&nodes[i], rest, dir);
            in_direction(nodes, from, dir, Some(i), Event::Arrow(dir, Some(from)))
        }
    }
}

/// `nextFocusPathInDirection`: the children past `from` that overlap it
/// across the direction, nearest first, then the top or left one.
fn in_direction<T>(nodes: &[Node<T>], from: Rect, dir: Dir, excluded: Option<usize>, event: Event) -> Option<Path> {
    let across = !dir.horizontal();
    let first = from.bound(dir.opposite());
    let mut candidates: Vec<usize> = (0..nodes.len())
        .filter(|&i| Some(i) != excluded)
        .filter(|&i| {
            let r = nodes[i].rect;
            if !r.overlaps(from, across) {
                return false;
            }
            let child_first = r.bound(dir.opposite());
            dir.is_after(child_first, first) || (child_first == first && dir.is_after(r.bound(dir), from.bound(dir)))
        })
        .collect();
    let positive_across = if across { Dir::Right } else { Dir::Down };
    candidates.sort_by(|&a, &b| {
        let (ra, rb) = (nodes[a].rect, nodes[b].rect);
        dir.order(ra.bound(dir.opposite()), rb.bound(dir.opposite())).then_with(|| {
            positive_across.order(ra.bound(positive_across.opposite()), rb.bound(positive_across.opposite()))
        })
    });
    for i in candidates {
        if let Some(mut p) = node_next(&nodes[i], None, event) {
            p.insert(0, i);
            return Some(p);
        }
    }
    vaguely(nodes, from, dir, excluded, event)
}

/// `nextFocusPathVaguelyInDirection`: anything past `from`, nearest side
/// centre first.
fn vaguely<T>(nodes: &[Node<T>], from: Rect, dir: Dir, excluded: Option<usize>, event: Event) -> Option<Path> {
    let h = dir.horizontal();
    let side = |r: Rect, d: Dir| -> (i64, i64) {
        let (main, cross) = (r.bound(d), r.center(!h));
        if h { (i64::from(main), i64::from(cross)) } else { (i64::from(cross), i64::from(main)) }
    };
    let (fx, fy) = side(from, dir);
    let mut candidates: Vec<(usize, i64)> = (0..nodes.len())
        .filter(|&i| Some(i) != excluded)
        .filter_map(|i| {
            let (cx, cy) = side(nodes[i].rect, dir.opposite());
            let (c, f) = if h { (cx, fx) } else { (cy, fy) };
            dir.is_after(c as i32, f as i32).then_some((i, (cx - fx).pow(2) + (cy - fy).pow(2)))
        })
        .collect();
    candidates.sort_by_key(|&(_, d)| d);
    for (i, _) in candidates {
        if let Some(mut p) = node_next(&nodes[i], None, event) {
            p.insert(0, i);
            return Some(p);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Rect = Rect { x: 0, y: 0, w: 400, h: 300 };

    /// An 18-pixel slot frame at (x, y).
    fn slot(id: u32, x: i32, y: i32) -> Node<u32> {
        Node::leaf(id, Rect::new(x, y, 18, 18), 0)
    }

    /// A rows x cols grid of slots numbered from `first`.
    fn grid(first: u32, x: i32, y: i32, rows: i32, cols: i32, tab: i32) -> Node<u32> {
        let slots =
            (0..rows * cols).map(|k| slot(first + k as u32, x + (k % cols) * 18, y + (k / cols) * 18)).collect();
        Node::slot_group(slots, tab)
    }

    /// A chest: 27 container slots (group 2), the 27-slot inventory (10)
    /// and the hotbar (11), in Java's slot positions.
    fn chest() -> Vec<Node<u32>> {
        vec![grid(0, 7, 17, 3, 9, 2), grid(100, 7, 83, 3, 9, 10), grid(200, 7, 141, 1, 9, 11)]
    }

    fn go(nodes: &[Node<u32>], from: Option<u32>, event: Event) -> Option<u32> {
        navigate(nodes, SCREEN, from.as_ref(), event)
    }

    fn arrow(d: Dir) -> Event {
        Event::Arrow(d, None)
    }

    #[test]
    fn rectangles_follow_screen_rectangle() {
        let r = Rect::new(10, 20, 18, 18);
        assert_eq!((r.bound(Dir::Left), r.bound(Dir::Right), r.bound(Dir::Up), r.bound(Dir::Down)), (10, 27, 20, 37));
        assert_eq!(r.border(Dir::Right), Rect::new(28, 20, 1, 18));
        assert_eq!(r.border(Dir::Up), Rect::new(10, 19, 18, 1));
        assert!(r.overlaps(Rect::new(27, 0, 5, 5), true));
        assert!(!r.overlaps(Rect::new(28, 0, 5, 5), true));
        assert_eq!(r.center(true), 18);
    }

    /// Tab enters each slot group at its first slot, in tab-order groups,
    /// and wraps round; Shift+Tab also enters a group at its first slot.
    #[test]
    fn tab_moves_between_groups_and_wraps() {
        let nodes = chest();
        assert_eq!(go(&nodes, None, Event::Tab(true)), Some(0));
        assert_eq!(go(&nodes, Some(13), Event::Tab(true)), Some(100));
        assert_eq!(go(&nodes, Some(100), Event::Tab(true)), Some(200));
        assert_eq!(go(&nodes, Some(205), Event::Tab(true)), Some(0), "wraps");
        assert_eq!(go(&nodes, None, Event::Tab(false)), Some(200));
        assert_eq!(go(&nodes, Some(200), Event::Tab(false)), Some(100), "Shift+Tab enters at the first slot");
        assert_eq!(go(&nodes, Some(0), Event::Tab(false)), Some(200), "wraps backwards");
        // Groups sort by tab order, not by where they are in the list.
        let mut reordered = chest();
        reordered.reverse();
        assert_eq!(go(&reordered, None, Event::Tab(true)), Some(0));
    }

    /// Arrows move within a group, then across into the next group in the
    /// same column (the border strip is the focused slot's, not the group's).
    #[test]
    fn arrows_move_within_and_between_groups() {
        let nodes = chest();
        assert_eq!(go(&nodes, Some(0), arrow(Dir::Right)), Some(1));
        assert_eq!(go(&nodes, Some(1), arrow(Dir::Down)), Some(10));
        assert_eq!(go(&nodes, Some(22), arrow(Dir::Down)), Some(104), "into the inventory, same column");
        assert_eq!(go(&nodes, Some(122), arrow(Dir::Down)), Some(204), "into the hotbar");
        assert_eq!(go(&nodes, Some(204), arrow(Dir::Up)), Some(122), "the inventory's bottom row");
        assert_eq!(go(&nodes, Some(124), arrow(Dir::Down)), Some(206));
        assert_eq!(go(&nodes, Some(204), arrow(Dir::Down)), None, "nothing below the hotbar");
        assert_eq!(go(&nodes, Some(8), arrow(Dir::Right)), None, "nothing right of the last column");
        assert_eq!(go(&nodes, Some(0), arrow(Dir::Up)), None);
        // From nothing focused, an arrow starts from the screen's far edge.
        assert_eq!(go(&nodes, None, arrow(Dir::Down)), Some(0));
        assert_eq!(go(&nodes, None, arrow(Dir::Up)), Some(200));
    }

    /// With nothing in line, the nearest element past the focused one by
    /// side centres (`nextFocusPathVaguelyInDirection`).
    #[test]
    fn arrows_fall_back_to_the_nearest_element() {
        // A furnace: input above fuel on the left, the result to the right
        // between them.
        let nodes = vec![
            Node::slot_group(vec![slot(1, 55, 16)], 4),
            Node::slot_group(vec![slot(2, 55, 52)], 6),
            Node::slot_group(vec![slot(3, 115, 34)], 8),
        ];
        assert_eq!(go(&nodes, Some(1), arrow(Dir::Right)), Some(3), "the result overlaps the input's row");
        assert_eq!(go(&nodes, Some(3), arrow(Dir::Left)), Some(1), "first by top among equals");
        let offset = vec![Node::slot_group(vec![slot(1, 0, 0)], 0), Node::slot_group(vec![slot(2, 40, 40)], 0)];
        assert_eq!(go(&offset, Some(1), arrow(Dir::Right)), Some(2), "nothing in line: the nearest past it");
        assert_eq!(go(&offset, Some(2), arrow(Dir::Up)), Some(1));
    }

    /// Inactive elements take no focus; a group with nothing active is
    /// skipped by Tab.
    #[test]
    fn inactive_elements_are_skipped() {
        let buttons = Node::group(
            Rect::new(60, 14, 108, 57),
            7,
            false,
            vec![
                Node::leaf(1, Rect::new(60, 14, 108, 19), 7).inactive(),
                Node::leaf(2, Rect::new(60, 33, 108, 19), 7),
                Node::leaf(3, Rect::new(60, 52, 108, 19), 7).inactive(),
            ],
        );
        let nodes = vec![Node::slot_group(vec![slot(9, 14, 46)], 4), buttons.clone()];
        assert_eq!(go(&nodes, Some(9), Event::Tab(true)), Some(2));
        assert_eq!(go(&nodes, Some(2), arrow(Dir::Down)), None);
        let none = vec![Node::slot_group(vec![slot(9, 14, 46)], 4), {
            let mut b = buttons;
            if let Kind::Group { children, .. } = &mut b.kind {
                children[1].active = false;
            }
            b
        }];
        assert_eq!(go(&none, Some(9), Event::Tab(true)), Some(9), "wraps past the empty group");
    }

    /// A container with Tab inside (the recipe book) steps through its
    /// children; a tab bar focuses its selected tab and leaves on Tab.
    #[test]
    fn tab_bars_and_open_containers() {
        let tabs = Node::tabs(
            Rect::new(0, 0, 35, 81),
            0,
            Some(1),
            vec![
                Node::leaf(10, Rect::new(0, 0, 35, 27), 0),
                Node::leaf(11, Rect::new(0, 27, 35, 27), 0),
                Node::leaf(12, Rect::new(0, 54, 35, 27), 0),
            ],
        );
        let book = Node::group(
            Rect::new(30, 0, 147, 166),
            0,
            true,
            vec![tabs, Node::leaf(20, Rect::new(55, 13, 81, 14), 0), Node::leaf(21, Rect::new(140, 12, 26, 16), 0)],
        );
        let nodes = vec![book, grid(100, 200, 100, 1, 3, 10)];
        assert_eq!(go(&nodes, None, Event::Tab(true)), Some(11), "the selected tab");
        assert_eq!(go(&nodes, Some(11), Event::Tab(true)), Some(20));
        assert_eq!(go(&nodes, Some(20), Event::Tab(true)), Some(21));
        assert_eq!(go(&nodes, Some(21), Event::Tab(true)), Some(100));
        assert_eq!(go(&nodes, Some(11), arrow(Dir::Down)), Some(12), "arrows move between tabs");
        assert_eq!(go(&nodes, Some(10), arrow(Dir::Up)), None);
    }

    #[test]
    fn helpers_find_leaves() {
        let nodes = chest();
        assert_eq!(path_to(&nodes, &104), Some(vec![1, 4]));
        assert_eq!(find(&nodes, &104).map(|n| n.rect), Some(Rect::new(7 + 4 * 18, 83, 18, 18)));
        assert_eq!(leaves(&nodes).len(), 63);
        assert!(find(&nodes, &999).is_none());
        assert_eq!(bounds(nodes[0].children()), Rect::new(7, 17, 162, 54));
    }
}
