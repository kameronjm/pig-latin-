//! Bounding-volume hierarchy over the triangle boxes of one mesh.
//!
//! The tree is built by median splits along the axis of widest centroid
//! spread, so it is balanced (depth at most about `log2(n)`) whatever the
//! input. Nodes are stored depth-first: the left child of inner node `k` is
//! `k + 1`, and `right` is stored explicitly. Leaves hold a range of entries
//! of `order`, which are triangle indices of the owning mesh.
//! Construction is O(n log n) time and O(n) extra memory; the vectors are
//! trimmed to their length, so a finished hierarchy keeps about 2/3 of a node
//! per triangle plus 4 bytes per triangle.

use plumb_math::Aabb;

/// Maximum number of triangles in a leaf.
pub(crate) const LEAF_SIZE: usize = 4;

/// One node: its box, the triangle count below it, and either a leaf range
/// (`count > 0`) or the index of the right child (`count == 0`).
#[derive(Debug, Clone, Copy)]
pub(crate) struct Node {
    pub(crate) bounds: Aabb,
    /// Number of triangles in the subtree.
    pub(crate) size: u32,
    /// Leaf: first index into `order`. Inner: unused.
    start: u32,
    /// Leaf: number of triangles (`> 0`). Inner: 0.
    count: u32,
    /// Inner: index of the right child. Leaf: unused.
    pub(crate) right: u32,
}

impl Node {
    pub(crate) fn is_leaf(&self) -> bool {
        self.count > 0
    }
}

/// Bounding-volume hierarchy over a fixed list of triangles.
#[derive(Debug, Clone)]
pub(crate) struct Bvh {
    pub(crate) nodes: Vec<Node>,
    /// Triangle indices, grouped by leaf.
    order: Vec<u32>,
}

impl Bvh {
    /// Builds the hierarchy over `boxes` (one per triangle). `boxes` must not
    /// be empty and must have at most `u32::MAX` entries. The entries of the
    /// result are positions in `boxes`; see [`Bvh::map_ids`].
    pub(crate) fn build(boxes: &[Aabb]) -> Bvh {
        let mut order: Vec<u32> = (0..boxes.len() as u32).collect();
        let mut nodes = Vec::with_capacity(2 * boxes.len() / LEAF_SIZE + 2);
        let n = order.len();
        build_range(boxes, &mut order, 0, n, &mut nodes);
        nodes.shrink_to_fit();
        order.shrink_to_fit();
        Bvh { nodes, order }
    }

    /// Replaces every entry `k` by `ids[k]`, so that entries become the
    /// caller's triangle indices. `ids` must be as long as `boxes` was.
    pub(crate) fn map_ids(&mut self, ids: &[u32]) {
        for o in &mut self.order {
            *o = ids[*o as usize];
        }
    }

    /// Number of triangles in the hierarchy.
    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.order.len()
    }

    /// Triangle indices stored in a leaf.
    pub(crate) fn leaf(&self, node: &Node) -> &[u32] {
        let s = node.start as usize;
        &self.order[s..s + node.count as usize]
    }
}

/// Appends the subtree over `order[lo..hi]` to `nodes` and returns its index.
fn build_range(
    boxes: &[Aabb],
    order: &mut [u32],
    lo: usize,
    hi: usize,
    nodes: &mut Vec<Node>,
) -> usize {
    let me = nodes.len();
    let slice = &mut order[lo..hi];
    let mut bounds = Aabb::empty();
    let mut cmin = [f64::INFINITY; 3];
    let mut cmax = [f64::NEG_INFINITY; 3];
    for &t in slice.iter() {
        let b = boxes[t as usize];
        bounds = bounds.union(&b);
        for k in 0..3 {
            let c = 0.5 * (b.min[k] + b.max[k]);
            cmin[k] = cmin[k].min(c);
            cmax[k] = cmax[k].max(c);
        }
    }
    let size = (hi - lo) as u32;
    if hi - lo <= LEAF_SIZE {
        nodes.push(Node {
            bounds,
            size,
            start: lo as u32,
            count: size,
            right: 0,
        });
        return me;
    }
    let mut axis = 0;
    for k in 1..3 {
        if cmax[k] - cmin[k] > cmax[axis] - cmin[axis] {
            axis = k;
        }
    }
    let mid = (hi - lo) / 2;
    let key = |t: &u32| {
        let b = &boxes[*t as usize];
        0.5 * (b.min[axis] + b.max[axis])
    };
    slice.select_nth_unstable_by(mid, |x, y| key(x).total_cmp(&key(y)));
    // Placeholder; the children are appended after it.
    nodes.push(Node {
        bounds,
        size,
        start: 0,
        count: 0,
        right: 0,
    });
    build_range(boxes, order, lo, lo + mid, nodes);
    let right = build_range(boxes, order, lo + mid, hi, nodes);
    nodes[me].right = right as u32;
    me
}
