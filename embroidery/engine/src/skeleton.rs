//! Thins a shape down to the center lines of its strokes, as a graph:
//! junctions and stroke ends are nodes, the strokes between them are edges.

use std::collections::{HashMap, HashSet};

use crate::raster::Region;

pub struct Node {
    pub pixels: Vec<usize>,
    pub edges: Vec<usize>,
    /// An arbitrary point on a closed ring, not a real end.
    pub on_ring: bool,
}

impl Node {
    fn is_loose_end(&self) -> bool {
        self.pixels.len() == 1 && self.edges.len() == 1 && !self.on_ring
    }

    pub fn is_junction(&self) -> bool {
        self.edges.len() > 2
    }
}

pub struct Edge {
    pub from: usize,
    pub to: usize,
    pub pixels: Vec<usize>,
}

pub struct Skeleton {
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
    /// Rough distance in pixels from each pixel to the edge of the shape.
    pub depth: Vec<f64>,
}

/// Rough distance to the edge in pixels, counting diagonal steps as 1.4.
pub fn depth_map(region: &Region) -> Vec<f64> {
    let (width, len) = (region.width, region.mask.len());
    let mut depth: Vec<f64> = region.mask.iter().map(|&m| if m { 1e6 } else { 0.0 }).collect();
    for i in width + 1..len - width - 1 {
        if region.mask[i] {
            depth[i] = (depth[i - 1] + 1.0)
                .min(depth[i - width] + 1.0)
                .min(depth[i - width - 1] + 1.4)
                .min(depth[i - width + 1] + 1.4);
        }
    }
    for i in (width + 1..len - width - 1).rev() {
        if region.mask[i] {
            depth[i] = depth[i]
                .min(depth[i + 1] + 1.0)
                .min(depth[i + width] + 1.0)
                .min(depth[i + width + 1] + 1.4)
                .min(depth[i + width - 1] + 1.4);
        }
    }
    depth
}

impl Skeleton {
    pub fn new(region: &Region, depth: Vec<f64>) -> Skeleton {
        const PRUNING_ROUNDS: usize = 5;
        let mut line = CenterLine::thin(region);
        line.remove_corners();
        let (mut nodes, mut edges) = line.graph();
        for _ in 0..PRUNING_ROUNDS {
            if !line.prune_spurs(&nodes, &edges, &depth) {
                break;
            }
            line.remove_corners();
            (nodes, edges) = line.graph();
        }
        Skeleton { nodes, edges, depth }
    }
}

/// Pixels of a one pixel wide line.
struct CenterLine {
    on: Vec<bool>,
    pixels: Vec<usize>,
    /// Steps to the 8 neighbours, clockwise from the one above.
    around: [isize; 8],
}

impl CenterLine {
    /// Zhang-Suen thinning: peel off edge pixels that don't hold the shape together.
    fn thin(region: &Region) -> CenterLine {
        let w = region.width as isize;
        let on = region.mask.clone();
        let pixels = (0..on.len()).filter(|&i| on[i]).collect();
        let mut line =
            CenterLine { on, pixels, around: [-w, -w + 1, 1, w + 1, w, w - 1, -1, -w - 1] };
        loop {
            let mut changed = false;
            for second_pass in [false, true] {
                let peel: Vec<usize> = line
                    .pixels
                    .iter()
                    .copied()
                    .filter(|&i| line.on[i] && line.can_peel(i, second_pass))
                    .collect();
                changed |= !peel.is_empty();
                for i in peel {
                    line.on[i] = false;
                }
            }
            line.drop_cleared();
            if !changed {
                return line;
            }
        }
    }

    fn neighbor(&self, i: usize, direction: usize) -> usize {
        (i as isize + self.around[direction % 8]) as usize
    }

    fn neighbors(&self, i: usize) -> impl Iterator<Item = usize> + '_ {
        (0..8).map(move |d| self.neighbor(i, d)).filter(|&j| self.on[j])
    }

    fn count(&self, i: usize) -> usize {
        self.neighbors(i).count()
    }

    fn drop_cleared(&mut self) {
        let on = &self.on;
        self.pixels.retain(|&i| on[i]);
    }

    fn can_peel(&self, i: usize, second_pass: bool) -> bool {
        let on = |d: usize| self.on[self.neighbor(i, d)];
        let count = self.count(i);
        let gaps_closed = (0..8).filter(|&d| !on(d) && on(d + 1)).count();
        if !(2..=6).contains(&count) || gaps_closed != 1 {
            return false;
        }
        let (up, right, down, left) = (on(0), on(2), on(4), on(6));
        if second_pass {
            !(up && left && (right || down))
        } else {
            !(right && down && (up || left))
        }
    }

    /// Remove staircase corners, so every pixel along a stroke has exactly two neighbours.
    fn remove_corners(&mut self) {
        for index in 0..self.pixels.len() {
            let i = self.pixels[index];
            if !self.on[i] || self.count(i) < 2 {
                continue;
            }
            let off = |d: usize| !self.on[self.neighbor(i, d)];
            let branches =
                [0, 2, 4, 6].iter().filter(|&&d| off(d) && !(off(d + 1) && off(d + 2))).count();
            if branches == 1 {
                self.on[i] = false;
            }
        }
        self.drop_cleared();
    }

    /// Cut off short side branches, which come from bumps in the outline.
    fn prune_spurs(&mut self, nodes: &[Node], edges: &[Edge], depth: &[f64]) -> bool {
        let mut changed = false;
        for edge in edges {
            let (from, to) = (&nodes[edge.from], &nodes[edge.to]);
            let junction = match (from.is_loose_end(), to.is_loose_end()) {
                (true, false) => to,
                (false, true) => from,
                _ => continue,
            };
            if edge.pixels.len() as f64 > depth[junction.pixels[0]] * 1.15 + 2.0 {
                continue;
            }
            for &p in edge.pixels.iter().filter(|p| !junction.pixels.contains(p)) {
                self.on[p] = false;
            }
            changed = true;
        }
        self.drop_cleared();
        changed
    }

    fn graph(&self) -> (Vec<Node>, Vec<Edge>) {
        let mut tracer = Tracer {
            line: self,
            nodes: Vec::new(),
            edges: Vec::new(),
            node_at: HashMap::new(),
            traced: HashSet::new(),
            direct_links: HashSet::new(),
        };
        tracer.find_nodes();
        tracer.trace_edges();
        tracer.trace_rings();
        (tracer.nodes, tracer.edges)
    }
}

struct Tracer<'a> {
    line: &'a CenterLine,
    nodes: Vec<Node>,
    edges: Vec<Edge>,
    node_at: HashMap<usize, usize>,
    traced: HashSet<usize>,
    /// Pairs of touching pixels from two different nodes.
    direct_links: HashSet<(usize, usize)>,
}

impl Tracer<'_> {
    /// Stroke ends have one neighbour. Junctions are clusters of pixels with three or more.
    fn find_nodes(&mut self) {
        for &i in &self.line.pixels {
            let count = self.line.count(i);
            if count == 2 || self.node_at.contains_key(&i) {
                continue;
            }
            let node = self.nodes.len();
            let mut pixels = vec![i];
            self.node_at.insert(i, node);
            let mut next = 0;
            while count > 2 && next < pixels.len() {
                for j in self.line.neighbors(pixels[next]) {
                    if !self.node_at.contains_key(&j) && self.line.count(j) > 2 {
                        self.node_at.insert(j, node);
                        pixels.push(j);
                    }
                }
                next += 1;
            }
            self.nodes.push(Node { pixels, edges: Vec::new(), on_ring: false });
        }
    }

    fn trace_edges(&mut self) {
        for node in 0..self.nodes.len() {
            for p in self.nodes[node].pixels.clone() {
                for j in self.line.neighbors(p) {
                    if self.node_at.get(&j) != Some(&node) {
                        self.trace(node, p, j);
                    }
                }
            }
        }
    }

    /// Whatever is left has no ends or junctions, so it must be a ring.
    fn trace_rings(&mut self) {
        for &i in &self.line.pixels {
            if self.traced.contains(&i) || self.node_at.contains_key(&i) {
                continue;
            }
            let node = self.nodes.len();
            self.node_at.insert(i, node);
            self.nodes.push(Node { pixels: vec![i], edges: Vec::new(), on_ring: true });
            if let Some(j) = self.line.neighbors(i).next() {
                self.trace(node, i, j);
            }
        }
    }

    /// Follow a stroke from a node until it reaches another one.
    fn trace(&mut self, from: usize, start: usize, first: usize) {
        let mut pixels = vec![start];
        let (mut previous, mut at) = (start, first);
        let to = loop {
            if let Some(&node) = self.node_at.get(&at) {
                break node;
            }
            if !self.traced.insert(at) {
                return;
            }
            pixels.push(at);
            let just_left = pixels.len() < 3;
            let next = self.line.neighbors(at).find(|j| {
                let back_to_start = just_left && self.node_at.get(j) == Some(&from);
                *j != previous && !back_to_start && !self.traced.contains(j)
            });
            let Some(next) = next else { return };
            previous = at;
            at = next;
        };
        pixels.push(at);
        if pixels.len() == 2 && !self.direct_links.insert((start.min(at), start.max(at))) {
            return;
        }
        let edge = self.edges.len();
        self.edges.push(Edge { from, to, pixels });
        self.nodes[from].edges.push(edge);
        if to != from {
            self.nodes[to].edges.push(edge);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn skeleton(inside: impl Fn(i32, i32) -> bool) -> Skeleton {
        let pixels: Vec<usize> = (0..120)
            .flat_map(|y| (0..120).map(move |x| (x, y)))
            .filter(|&(x, y)| inside(x, y))
            .map(|(x, y)| (y * 120 + x) as usize)
            .collect();
        let region = Region::new(&pixels, 120);
        let depth = depth_map(&region);
        Skeleton::new(&region, depth)
    }

    #[test]
    fn a_letter_t_has_three_strokes() {
        let t = skeleton(|x, y| {
            (10..110).contains(&x) && (10..26).contains(&y)
                || (52..68).contains(&x) && (10..110).contains(&y)
        });
        assert_eq!(t.edges.len(), 3);
        assert_eq!(t.nodes.iter().filter(|n| n.is_junction()).count(), 1);
    }

    #[test]
    fn a_letter_o_is_one_ring() {
        let o = skeleton(|x, y| {
            let r = f64::hypot(f64::from(x) - 60.0, f64::from(y) - 60.0);
            (30.0..45.0).contains(&r)
        });
        assert_eq!(o.edges.len(), 1);
        assert!(o.nodes[0].on_ring);
    }
}
