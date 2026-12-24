//! Geometry stores stable window IDs. Resizing, zoom and projection to a
//! narrow terminal never rebuild a window or change its pending work.
use super::{Axis, ClientWindow, MIN_WINDOW_HEIGHT, MIN_WINDOW_WIDTH, Pane, Rect};
use crate::plugins::config::{LayoutKind, LayoutNode};
use anyhow::{Result, ensure};

pub(super) enum Tree {
    Leaf(u64),
    Split(Axis, Vec<Child>),
}

pub(super) struct Child {
    size: Option<usize>,
    tree: Tree,
}

impl Tree {
    pub fn configured(
        node: &LayoutNode,
        windows: &mut impl Iterator<Item = ClientWindow>,
        items: &mut Vec<Pane>,
    ) -> Self {
        let (axis, children) = match &node.kind {
            LayoutKind::Window { name, .. } => {
                let app = windows.next().expect("prepared window for every leaf");
                let id = app.plug.id;
                items.push(Pane {
                    name: Some(name.clone()),
                    app,
                });
                return Self::Leaf(id);
            }
            LayoutKind::Columns(children) => (Axis::Columns, children),
            LayoutKind::Rows(children) => (Axis::Rows, children),
        };
        Self::Split(
            axis,
            children
                .iter()
                .map(|child| Child {
                    size: child.size,
                    tree: Self::configured(child, windows, items),
                })
                .collect(),
        )
    }

    fn minimum(&self, axis: Axis) -> usize {
        match self {
            Self::Leaf(_) => match axis {
                Axis::Columns => MIN_WINDOW_WIDTH,
                Axis::Rows => MIN_WINDOW_HEIGHT,
            },
            Self::Split(direction, children) if *direction == axis => children
                .iter()
                .map(|child| child.size.unwrap_or_else(|| child.tree.minimum(axis)))
                .sum(),
            Self::Split(_, children) => children
                .iter()
                .map(|child| child.tree.minimum(axis))
                .max()
                .unwrap(),
        }
    }

    pub fn fits(&self, area: Rect) -> bool {
        area == self.expand(area)
    }

    pub fn expand(&self, area: Rect) -> Rect {
        Rect {
            w: area.w.max(self.minimum(Axis::Columns)),
            h: area.h.max(self.minimum(Axis::Rows)),
            ..area
        }
    }

    pub fn place(&self, area: Rect, rects: &mut Vec<Rect>) {
        let Self::Split(axis, children) = self else {
            rects.push(area);
            return;
        };
        let total = area.length(*axis);
        let mut offset = 0;
        for (child, length) in children.iter().zip(lengths(children, *axis, total)) {
            let rect = match axis {
                Axis::Columns => Rect {
                    x: area.x + offset,
                    w: length,
                    ..area
                },
                Axis::Rows => Rect {
                    y: area.y + offset,
                    h: length,
                    ..area
                },
            };
            child.tree.place(rect, rects);
            offset += length;
        }
    }

    pub fn path(&self, id: u64) -> Vec<usize> {
        let mut path = vec![];
        assert!(
            self.locate(id, &mut path),
            "pane missing from the split tree"
        );
        path
    }

    fn locate(&self, id: u64, path: &mut Vec<usize>) -> bool {
        match self {
            Self::Leaf(leaf) => *leaf == id,
            Self::Split(_, children) => children.iter().enumerate().any(|(index, child)| {
                path.push(index);
                if child.tree.locate(id, path) {
                    return true;
                }
                path.pop();
                false
            }),
        }
    }

    fn at(&mut self, path: &[usize]) -> &mut Self {
        let mut tree = self;
        for &index in path {
            let Self::Split(_, children) = tree else {
                unreachable!()
            };
            tree = &mut children[index].tree;
        }
        tree
    }

    pub fn split(&mut self, id: u64, axis: Axis, new: u64) {
        let path = self.path(id);
        let leaf = |id| Child {
            size: None,
            tree: Self::Leaf(id),
        };
        *self.at(&path) = Self::Split(axis, vec![leaf(id), leaf(new)]);
    }

    // Focus the next sibling, or the preceding sibling's last leaf at the end.
    pub fn remove(&mut self, id: u64) -> bool {
        let path = self.path(id);
        let (&index, ancestors) = path.split_last().unwrap();
        let parent = self.at(ancestors);
        let Self::Split(_, children) = parent else {
            unreachable!()
        };
        children.remove(index);
        let last = index == children.len();
        if children.len() == 1 {
            *parent = children.pop().unwrap().tree;
        } else if children.iter().all(|child| child.size.is_some()) {
            // Removing the only flexible child leaves its neighbour the slack.
            children[index - usize::from(last)].size = None;
        }
        last
    }

    pub fn resize(&mut self, id: u64, axis: Axis, delta: i32, area: Rect) -> Result<()> {
        let path = self.path(id);
        ensure!(
            self.move_divider(&path, axis, delta, area.length(axis))?,
            "No divider on that axis"
        );
        Ok(())
    }

    fn move_divider(
        &mut self,
        path: &[usize],
        axis: Axis,
        delta: i32,
        total: usize,
    ) -> Result<bool> {
        let Self::Split(direction, children) = self else {
            return Ok(false);
        };
        let index = path[0];
        if *direction != axis {
            return children[index]
                .tree
                .move_divider(&path[1..], axis, delta, total);
        }
        let sizes = lengths(children, axis, total);
        if children[index]
            .tree
            .move_divider(&path[1..], axis, delta, sizes[index])?
        {
            return Ok(true);
        }
        let next = if index + 1 < children.len() {
            index + 1
        } else {
            index - 1
        };
        let combined = sizes[index] + sizes[next];
        let size = sizes[index].saturating_add_signed(delta as isize).clamp(
            children[index].tree.minimum(axis),
            combined - children[next].tree.minimum(axis),
        );
        ensure!(size != sizes[index], "Window at minimum size");

        // Keep this divider in cells. Leave at least one flexible child to
        // absorb terminal resizes, preferring a child that was already flexible.
        let outside_flex = children
            .iter()
            .enumerate()
            .any(|(i, child)| i != index && i != next && child.size.is_none());
        if outside_flex || children[next].size.is_none() {
            children[index].size = Some(size);
        }
        if outside_flex || children[next].size.is_some() {
            children[next].size = Some(combined - size);
        }
        Ok(true)
    }
}

fn lengths(children: &[Child], axis: Axis, total: usize) -> Vec<usize> {
    let mut free = total;
    let mut sizes = vec![0; children.len()];
    let mut flexible = Vec::new();
    for (i, child) in children.iter().enumerate() {
        if let Some(size) = child.size {
            sizes[i] = size;
            free -= size;
        } else {
            flexible.push((i, child.tree.minimum(axis)));
        }
    }
    // If an equal share would clip a nested split, reserve its minimum
    // before distributing the rest. The earliest flexible children get
    // any remainder, irrespective of how many fixed cells preceded them.
    flexible.sort_unstable_by_key(|&(_, minimum)| std::cmp::Reverse(minimum));
    let mut count = flexible.len();
    for (i, minimum) in flexible {
        if minimum <= free / count {
            break;
        }
        sizes[i] = minimum;
        free -= minimum;
        count -= 1;
    }
    for size in sizes.iter_mut().filter(|size| **size == 0) {
        *size = free.div_ceil(count);
        free -= *size;
        count -= 1;
    }
    sizes
}
