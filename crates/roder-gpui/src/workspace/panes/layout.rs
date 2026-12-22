use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[cfg(test)]
mod tests;

const DIVIDER: f32 = 7.;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Split {
    Right,
    Down,
}

/// The edge of a pane where a dropped thread opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Side {
    Left,
    Right,
    Top,
    Bottom,
}

/// Leaves identify threads. Only proportions survive a change in window size.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) enum Layout {
    Leaf(usize),
    Pair {
        direction: Split,
        fraction: f32,
        children: Box<[Layout; 2]>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Divider {
    /// False goes left/up, true goes right/down.
    pub path: Vec<bool>,
    pub direction: Split,
    pub rect: Rect,
}

impl Rect {
    /// The nearest edge, relative to the pane's shape. `None` outside it.
    pub(super) fn side(self, x: f32, y: f32) -> Option<Side> {
        let (x, y) = ((x - self.x) / self.width, (y - self.y) / self.height);
        if !(0. ..1.).contains(&x) || !(0. ..1.).contains(&y) {
            return None;
        }
        [
            (x, Side::Left),
            (1. - x, Side::Right),
            (y, Side::Top),
            (1. - y, Side::Bottom),
        ]
        .into_iter()
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, side)| side)
    }

    /// The half that a thread dropped on `side` would fill.
    pub(super) fn half(self, side: Side) -> Self {
        let (width, height) = (self.width / 2., self.height / 2.);
        match side {
            Side::Left => Self { width, ..self },
            Side::Right => Self {
                x: self.x + width,
                width,
                ..self
            },
            Side::Top => Self { height, ..self },
            Side::Bottom => Self {
                y: self.y + height,
                height,
                ..self
            },
        }
    }
}

impl Layout {
    pub(crate) fn contains(&self, id: usize) -> bool {
        match self {
            Self::Leaf(thread) => *thread == id,
            Self::Pair { children, .. } => children.iter().any(|child| child.contains(id)),
        }
    }

    pub(crate) fn ids(&self) -> Vec<usize> {
        fn visit(layout: &Layout, ids: &mut Vec<usize>) {
            match layout {
                Layout::Leaf(id) => ids.push(*id),
                Layout::Pair { children, .. } => {
                    for child in children.iter() {
                        visit(child, ids);
                    }
                }
            }
        }
        let mut ids = Vec::new();
        visit(self, &mut ids);
        ids
    }

    fn leaf_mut(&mut self, id: usize) -> Option<&mut Self> {
        match self {
            Self::Leaf(thread) if *thread == id => Some(self),
            Self::Leaf(_) => None,
            Self::Pair { children, .. } => children.iter_mut().find_map(|child| child.leaf_mut(id)),
        }
    }

    /// Move threads between slots without changing any split or divider.
    pub(super) fn swap(&mut self, a: usize, b: usize) -> bool {
        if a == b || !self.contains(a) || !self.contains(b) {
            return false;
        }
        fn exchange(tree: &mut Layout, a: usize, b: usize) {
            match tree {
                Layout::Leaf(id) if *id == a => *id = b,
                Layout::Leaf(id) if *id == b => *id = a,
                Layout::Leaf(_) => {}
                Layout::Pair { children, .. } => {
                    for child in children.iter_mut() {
                        exchange(child, a, b);
                    }
                }
            }
        }
        exchange(self, a, b);
        true
    }

    pub(crate) fn replace(&mut self, old: usize, new: usize) {
        if !self.contains(new)
            && let Some(leaf) = self.leaf_mut(old)
        {
            *leaf = Self::Leaf(new);
        }
    }

    /// Return the thread to focus. A thread already in the layout gets a
    /// fresh neighbor instead of a second pane for the same controller.
    pub(super) fn split_thread(
        &mut self,
        active: usize,
        requested: usize,
        next: usize,
        direction: Split,
    ) -> usize {
        if self.contains(requested) {
            self.split(requested, next, direction);
            next
        } else {
            self.split(active, requested, direction);
            requested
        }
    }

    pub(crate) fn split(&mut self, id: usize, new: usize, direction: Split) {
        if !self.contains(new)
            && let Some(leaf) = self.leaf_mut(id)
        {
            *leaf = Self::Pair {
                direction,
                fraction: 0.5,
                children: Box::new([Self::Leaf(id), Self::Leaf(new)]),
            };
        }
    }

    /// Put `id` beside `target`, moving it if it already has a pane.
    pub(super) fn dock(&mut self, id: usize, target: usize, side: Side) -> bool {
        if id == target || !self.contains(target) {
            return false;
        }
        self.remove(id);
        let direction = match side {
            Side::Left | Side::Right => Split::Right,
            Side::Top | Side::Bottom => Split::Down,
        };
        self.split(target, id, direction);
        if matches!(side, Side::Left | Side::Top) {
            self.swap(target, id);
        }
        true
    }

    /// Promote the sibling and focus the leaf on its newly exposed side.
    pub(crate) fn remove(&mut self, id: usize) -> Option<usize> {
        let Self::Pair { children, .. } = self else {
            return None;
        };
        let Some(side) = children.iter().position(|child| *child == Self::Leaf(id)) else {
            return children.iter_mut().find_map(|child| child.remove(id));
        };
        *self = std::mem::replace(&mut children[1 - side], Self::Leaf(id));
        let mut neighbor = &*self;
        loop {
            match neighbor {
                Self::Leaf(id) => return Some(*id),
                Self::Pair { children, .. } => neighbor = &children[side],
            }
        }
    }

    /// Translate thread IDs to or from a snapshot, pruning unavailable or
    /// duplicate leaves without discarding a surviving subtree.
    pub(crate) fn remap(&self, lookup: impl Fn(usize) -> Option<usize>) -> Option<Self> {
        let mut seen = HashSet::new();
        self.map_leaves(&mut |id| lookup(id).filter(|mapped| seen.insert(*mapped)))
    }

    fn map_leaves(&self, lookup: &mut impl FnMut(usize) -> Option<usize>) -> Option<Self> {
        match self {
            Self::Leaf(id) => lookup(*id).map(Self::Leaf),
            Self::Pair {
                direction,
                fraction,
                children,
            } => {
                let a = children[0].map_leaves(lookup);
                let b = children[1].map_leaves(lookup);
                match (a, b) {
                    (Some(left), Some(right)) => Some(Self::Pair {
                        direction: *direction,
                        fraction: *fraction,
                        children: Box::new([left, right]),
                    }),
                    (a, b) => a.or(b),
                }
            }
        }
    }

    pub(crate) fn geometry(&self, width: f32, height: f32) -> (Vec<(usize, Rect)>, Vec<Divider>) {
        let mut panes = Vec::new();
        let mut dividers = Vec::new();
        self.place(
            Rect::new(width, height),
            &mut Vec::new(),
            &mut panes,
            &mut dividers,
        );
        (panes, dividers)
    }

    fn place(
        &self,
        rect: Rect,
        path: &mut Vec<bool>,
        panes: &mut Vec<(usize, Rect)>,
        dividers: &mut Vec<Divider>,
    ) {
        match self {
            Self::Leaf(id) => panes.push((*id, rect)),
            Self::Pair {
                direction,
                fraction,
                children,
            } => {
                let [a, divider, b] = rect.partition(*direction, *fraction, children);
                dividers.push(Divider {
                    path: path.clone(),
                    direction: *direction,
                    rect: divider,
                });
                for (index, child_rect) in [a, b].into_iter().enumerate() {
                    path.push(index == 1);
                    children[index].place(child_rect, path, panes, dividers);
                    path.pop();
                }
            }
        }
    }

    /// The cursor and all rectangles use the same origin at the project's top left.
    pub(crate) fn resize(&mut self, path: &[bool], x: f32, y: f32, width: f32, height: f32) {
        let mut rect = Rect::new(width, height);
        let mut node = self;
        for &second in path {
            let Self::Pair {
                direction,
                fraction,
                children,
            } = node
            else {
                return;
            };
            let [a, _, b] = rect.partition(*direction, *fraction, children);
            rect = if second { b } else { a };
            node = &mut children[usize::from(second)];
        }
        if let Self::Pair {
            direction,
            fraction,
            children,
        } = node
        {
            let (span, offset) = match direction {
                Split::Right => (rect.width, x - rect.x),
                Split::Down => (rect.height, y - rect.y),
            };
            let available = span - DIVIDER;
            if available > 0. && offset.is_finite() {
                let first = constrain(*direction, children, available, offset - DIVIDER * 0.5);
                *fraction = first / available;
            }
        }
    }

    fn minimum(&self, axis: Split) -> f32 {
        match self {
            Self::Leaf(_) => match axis {
                Split::Right => 320.,
                Split::Down => 220.,
            },
            Self::Pair {
                direction,
                children,
                ..
            } => {
                let [a, b] = children.each_ref().map(|child| child.minimum(axis));
                if *direction == axis {
                    a + DIVIDER + b
                } else {
                    a.max(b)
                }
            }
        }
    }
}

fn constrain(axis: Split, children: &[Layout; 2], available: f32, desired: f32) -> f32 {
    let [a, b] = children.each_ref().map(|child| child.minimum(axis));
    if available < a + b {
        // Shrink both sides proportionately when even their minima cannot fit.
        (available * a / (a + b)).round().min(available)
    } else {
        desired.round().clamp(a, available - b)
    }
}

impl Rect {
    fn new(width: f32, height: f32) -> Self {
        Self {
            x: 0.,
            y: 0.,
            width: width.max(0.),
            height: height.max(0.),
        }
    }

    fn partition(self, axis: Split, fraction: f32, children: &[Layout; 2]) -> [Self; 3] {
        let span = match axis {
            Split::Right => self.width,
            Split::Down => self.height,
        };
        let gap = DIVIDER.min(span);
        let available = span - gap;
        let first = constrain(axis, children, available, available * fraction);
        let second = available - first;
        match axis {
            Split::Right => [
                Self {
                    width: first,
                    ..self
                },
                Self {
                    x: self.x + first,
                    width: gap,
                    ..self
                },
                Self {
                    x: self.x + first + gap,
                    width: second,
                    ..self
                },
            ],
            Split::Down => [
                Self {
                    height: first,
                    ..self
                },
                Self {
                    y: self.y + first,
                    height: gap,
                    ..self
                },
                Self {
                    y: self.y + first + gap,
                    height: second,
                    ..self
                },
            ],
        }
    }
}
