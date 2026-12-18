//! Java collection semantics that leak into worldgen results.
//!
//! Vanilla iterates `HashSet<BlockPos>`s while consuming randomness or mutating the world (tree
//! decorators, leaf distance propagation), so the iteration order of `java.util.HashMap` has to be
//! reproduced: power-of-two tables, `h ^ (h >>> 16)` spreading, tail insertion, order preserving
//! splits on resize.

use crate::structure::geom::BlockPos;

/// `Object.hashCode()` of a key.
pub trait JavaHash {
    fn java_hash(&self) -> i32;
    fn java_compare(&self, other: &Self) -> i32;
}

impl JavaHash for BlockPos {
    /// `Vec3i.hashCode`.
    #[inline]
    fn java_hash(&self) -> i32 {
        (self.y.wrapping_add(self.z.wrapping_mul(31)))
            .wrapping_mul(31)
            .wrapping_add(self.x)
    }

    /// `Vec3i.compareTo`: y, then z, then x.
    #[inline]
    fn java_compare(&self, other: &Self) -> i32 {
        if self.y != other.y {
            self.y.wrapping_sub(other.y)
        } else if self.z != other.z {
            self.z.wrapping_sub(other.z)
        } else {
            self.x.wrapping_sub(other.x)
        }
    }
}

/// `HashMap.hash`.
#[inline]
fn spread(h: i32) -> u32 {
    let h = h as u32;
    h ^ (h >> 16)
}

#[derive(Clone)]
struct TreeNode<T> {
    hash: u32,
    value: T,
    left: Option<usize>,
    right: Option<usize>,
    parent: Option<usize>,
    red: bool,
    prev: Option<usize>,
    next: Option<usize>,
}

#[derive(Clone)]
enum Bucket<T> {
    List(Vec<(u32, T)>),
    Tree(TreeBin<T>),
}

#[derive(Clone)]
struct TreeBin<T> {
    nodes: Vec<Option<TreeNode<T>>>,
    head: usize,
    len: usize,
}

impl<T: JavaHash + PartialEq + Copy> TreeBin<T> {
    fn new() -> Self {
        Self {
            nodes: Vec::new(),
            head: 0,
            len: 0,
        }
    }

    fn node(&self, i: usize) -> &TreeNode<T> {
        self.nodes[i].as_ref().expect("live tree node")
    }

    fn node_mut(&mut self, i: usize) -> &mut TreeNode<T> {
        self.nodes[i].as_mut().expect("live tree node")
    }

    fn hash(&self, i: usize) -> u32 {
        self.node(i).hash
    }

    fn value(&self, i: usize) -> T {
        self.node(i).value
    }

    fn left(&self, i: usize) -> Option<usize> {
        self.node(i).left
    }

    fn right(&self, i: usize) -> Option<usize> {
        self.node(i).right
    }

    fn parent(&self, i: usize) -> Option<usize> {
        self.node(i).parent
    }

    fn red(&self, i: usize) -> bool {
        self.node(i).red
    }

    fn prev(&self, i: usize) -> Option<usize> {
        self.node(i).prev
    }

    fn next(&self, i: usize) -> Option<usize> {
        self.node(i).next
    }

    fn set_left(&mut self, i: usize, v: Option<usize>) {
        self.node_mut(i).left = v;
    }

    fn set_right(&mut self, i: usize, v: Option<usize>) {
        self.node_mut(i).right = v;
    }

    fn set_parent(&mut self, i: usize, v: Option<usize>) {
        self.node_mut(i).parent = v;
    }

    fn set_red(&mut self, i: usize, v: bool) {
        self.node_mut(i).red = v;
    }

    fn set_prev(&mut self, i: usize, v: Option<usize>) {
        self.node_mut(i).prev = v;
    }

    fn set_next(&mut self, i: usize, v: Option<usize>) {
        self.node_mut(i).next = v;
    }

    fn root_of(&self, mut i: usize) -> usize {
        while let Some(p) = self.parent(i) {
            i = p;
        }
        i
    }

    fn rotate_left(&mut self, mut root: usize, p: usize) -> usize {
        let Some(r) = self.right(p) else {
            return root;
        };
        let rl = self.left(r);
        self.set_right(p, rl);
        if let Some(rl) = rl {
            self.set_parent(rl, Some(p));
        }
        let pp = self.parent(p);
        self.set_parent(r, pp);
        if let Some(pp) = pp {
            if self.left(pp) == Some(p) {
                self.set_left(pp, Some(r));
            } else {
                self.set_right(pp, Some(r));
            }
        } else {
            root = r;
            self.set_red(r, false);
        }
        self.set_left(r, Some(p));
        self.set_parent(p, Some(r));
        root
    }

    fn rotate_right(&mut self, mut root: usize, p: usize) -> usize {
        let Some(l) = self.left(p) else {
            return root;
        };
        let lr = self.right(l);
        self.set_left(p, lr);
        if let Some(lr) = lr {
            self.set_parent(lr, Some(p));
        }
        let pp = self.parent(p);
        self.set_parent(l, pp);
        if let Some(pp) = pp {
            if self.right(pp) == Some(p) {
                self.set_right(pp, Some(l));
            } else {
                self.set_left(pp, Some(l));
            }
        } else {
            root = l;
            self.set_red(l, false);
        }
        self.set_right(l, Some(p));
        self.set_parent(p, Some(l));
        root
    }

    fn balance_insertion(&mut self, mut root: usize, mut x: usize) -> usize {
        self.set_red(x, true);
        loop {
            let Some(xp) = self.parent(x) else {
                self.set_red(x, false);
                return x;
            };
            if !self.red(xp) {
                return root;
            }
            let Some(xpp) = self.parent(xp) else {
                return root;
            };
            if self.left(xpp) == Some(xp) {
                let xppr = self.right(xpp);
                if let Some(xppr) = xppr
                    && self.red(xppr)
                {
                    self.set_red(xppr, false);
                    self.set_red(xp, false);
                    self.set_red(xpp, true);
                    x = xpp;
                } else {
                    if self.right(xp) == Some(x) {
                        root = self.rotate_left(root, xp);
                        x = xp;
                    }
                    if let Some(xp2) = self.parent(x) {
                        self.set_red(xp2, false);
                        if let Some(xpp2) = self.parent(xp2) {
                            self.set_red(xpp2, true);
                            root = self.rotate_right(root, xpp2);
                        }
                    }
                }
            } else {
                let xppl = self.left(xpp);
                if let Some(xppl) = xppl
                    && self.red(xppl)
                {
                    self.set_red(xppl, false);
                    self.set_red(xp, false);
                    self.set_red(xpp, true);
                    x = xpp;
                } else {
                    if self.left(xp) == Some(x) {
                        root = self.rotate_right(root, xp);
                        x = xp;
                    }
                    if let Some(xp2) = self.parent(x) {
                        self.set_red(xp2, false);
                        if let Some(xpp2) = self.parent(xp2) {
                            self.set_red(xpp2, true);
                            root = self.rotate_left(root, xpp2);
                        }
                    }
                }
            }
        }
    }

    fn balance_deletion(&mut self, mut root: usize, mut x: Option<usize>) -> usize {
        loop {
            let Some(xi) = x else {
                return root;
            };
            if xi == root {
                return root;
            }
            let Some(xp) = self.parent(xi) else {
                self.set_red(xi, false);
                return xi;
            };
            if self.red(xi) {
                self.set_red(xi, false);
                return root;
            }
            if self.left(xp) == Some(xi) {
                let mut xpr = self.right(xp);
                if let Some(xpri) = xpr
                    && self.red(xpri)
                {
                    self.set_red(xpri, false);
                    self.set_red(xp, true);
                    root = self.rotate_left(root, xp);
                    xpr = self.parent(xi).and_then(|p| self.right(p));
                }
                let Some(xpri) = xpr else {
                    x = Some(xp);
                    continue;
                };
                let sl = self.left(xpri);
                let sr = self.right(xpri);
                if !sr.is_some_and(|i| self.red(i)) && !sl.is_some_and(|i| self.red(i)) {
                    self.set_red(xpri, true);
                    x = Some(xp);
                } else {
                    if !sr.is_some_and(|i| self.red(i)) {
                        if let Some(sl) = sl {
                            self.set_red(sl, false);
                        }
                        self.set_red(xpri, true);
                        root = self.rotate_right(root, xpri);
                        xpr = self.parent(xi).and_then(|p| self.right(p));
                    }
                    if let Some(xpri) = xpr {
                        let xp_red = self.parent(xpri).is_some_and(|p| self.red(p));
                        self.set_red(xpri, xp_red);
                        if let Some(sr) = self.right(xpri) {
                            self.set_red(sr, false);
                        }
                    }
                    if let Some(xp) = self.parent(xi) {
                        self.set_red(xp, false);
                        root = self.rotate_left(root, xp);
                    }
                    x = Some(root);
                }
            } else {
                let mut xpl = self.left(xp);
                if let Some(xpli) = xpl
                    && self.red(xpli)
                {
                    self.set_red(xpli, false);
                    self.set_red(xp, true);
                    root = self.rotate_right(root, xp);
                    xpl = self.parent(xi).and_then(|p| self.left(p));
                }
                let Some(xpli) = xpl else {
                    x = Some(xp);
                    continue;
                };
                let sl = self.left(xpli);
                let sr = self.right(xpli);
                if !sl.is_some_and(|i| self.red(i)) && !sr.is_some_and(|i| self.red(i)) {
                    self.set_red(xpli, true);
                    x = Some(xp);
                } else {
                    if !sl.is_some_and(|i| self.red(i)) {
                        if let Some(sr) = sr {
                            self.set_red(sr, false);
                        }
                        self.set_red(xpli, true);
                        root = self.rotate_left(root, xpli);
                        xpl = self.parent(xi).and_then(|p| self.left(p));
                    }
                    if let Some(xpli) = xpl {
                        let xp_red = self.parent(xpli).is_some_and(|p| self.red(p));
                        self.set_red(xpli, xp_red);
                        if let Some(sl) = self.left(xpli) {
                            self.set_red(sl, false);
                        }
                    }
                    if let Some(xp) = self.parent(xi) {
                        self.set_red(xp, false);
                        root = self.rotate_right(root, xp);
                    }
                    x = Some(root);
                }
            }
        }
    }

    fn move_root_to_front(&mut self, root: usize) {
        if self.head == root {
            return;
        }
        let first = self.head;
        let rp = self.prev(root);
        let rn = self.next(root);
        if let Some(rn) = rn {
            self.set_prev(rn, rp);
        }
        if let Some(rp) = rp {
            self.set_next(rp, rn);
        }
        self.set_prev(first, Some(root));
        self.set_next(root, Some(first));
        self.set_prev(root, None);
        self.head = root;
    }

    fn treeify_order(&mut self, order: Vec<(u32, T)>) {
        self.nodes.clear();
        self.len = order.len();
        for (i, (hash, value)) in order.into_iter().enumerate() {
            self.nodes.push(Some(TreeNode {
                hash,
                value,
                left: None,
                right: None,
                parent: None,
                red: false,
                prev: i.checked_sub(1),
                next: None,
            }));
        }
        for i in 0..self.nodes.len() {
            if i + 1 < self.nodes.len() {
                self.set_next(i, Some(i + 1));
            }
        }
        let mut root: Option<usize> = None;
        for x in 0..self.nodes.len() {
            self.set_left(x, None);
            self.set_right(x, None);
            self.set_parent(x, None);
            self.set_red(x, false);
            if root.is_none() {
                root = Some(x);
                continue;
            }
            let h = self.hash(x);
            let value = self.value(x);
            let mut p = root.unwrap();
            loop {
                let ph = self.hash(p);
                let dir = if ph > h {
                    -1
                } else if ph < h {
                    1
                } else {
                    let c = value.java_compare(&self.value(p));
                    if c != 0 { c } else { 0 }
                };
                let next = if dir <= 0 {
                    self.left(p)
                } else {
                    self.right(p)
                };
                if let Some(next) = next {
                    p = next;
                } else {
                    self.set_parent(x, Some(p));
                    if dir <= 0 {
                        self.set_left(p, Some(x));
                    } else {
                        self.set_right(p, Some(x));
                    }
                    root = Some(self.balance_insertion(root.unwrap(), x));
                    break;
                }
            }
        }
        if let Some(root) = root {
            self.move_root_to_front(root);
        }
    }

    fn find(&self, h: u32, value: &T) -> Option<usize> {
        let mut p = self.head;
        loop {
            let ph = self.hash(p);
            if ph > h {
                p = self.left(p)?;
            } else if ph < h {
                p = self.right(p)?;
            } else {
                let pv = self.value(p);
                if pv == *value {
                    return Some(p);
                }
                let c = value.java_compare(&pv);
                if c < 0 {
                    p = self.left(p)?;
                } else if c > 0 {
                    p = self.right(p)?;
                } else {
                    let mut stack = vec![self.left(p), self.right(p)];
                    while let Some(q) = stack.pop() {
                        let Some(q) = q else { continue };
                        if self.hash(q) == h && self.value(q) == *value {
                            return Some(q);
                        }
                        stack.push(self.left(q));
                        stack.push(self.right(q));
                    }
                    return None;
                }
            }
        }
    }

    fn insert(&mut self, h: u32, value: T) -> bool {
        let root = self.root_of(self.head);
        let mut p = root;
        loop {
            let ph = self.hash(p);
            let dir = if ph > h {
                -1
            } else if ph < h {
                1
            } else {
                let pv = self.value(p);
                if pv == value {
                    return false;
                }
                let c = value.java_compare(&pv);
                if c != 0 { c } else { 0 }
            };
            let next = if dir <= 0 {
                self.left(p)
            } else {
                self.right(p)
            };
            if let Some(next) = next {
                p = next;
                continue;
            }
            let xpn = self.next(p);
            let x = self.nodes.len();
            self.nodes.push(Some(TreeNode {
                hash: h,
                value,
                left: None,
                right: None,
                parent: Some(p),
                red: false,
                prev: Some(p),
                next: xpn,
            }));
            if dir <= 0 {
                self.set_left(p, Some(x));
            } else {
                self.set_right(p, Some(x));
            }
            self.set_next(p, Some(x));
            if let Some(xpn) = xpn {
                self.set_prev(xpn, Some(x));
            }
            let new_root = self.balance_insertion(root, x);
            self.move_root_to_front(new_root);
            self.len += 1;
            return true;
        }
    }

    fn order(&self) -> Vec<(u32, T)> {
        let mut out = Vec::with_capacity(self.len);
        let mut cur = Some(self.head);
        while let Some(i) = cur {
            out.push((self.hash(i), self.value(i)));
            cur = self.next(i);
        }
        out
    }

    fn remove(&mut self, h: u32, value: &T) -> bool {
        let Some(p) = self.find(h, value) else {
            return false;
        };
        let succ = self.next(p);
        let pred = self.prev(p);
        let mut first = self.head;
        if pred.is_none() {
            first = succ.unwrap_or(0);
            if let Some(succ) = succ {
                self.head = succ;
            }
        } else if let Some(pred) = pred {
            self.set_next(pred, succ);
        }
        if let Some(succ) = succ {
            self.set_prev(succ, pred);
        }
        if pred.is_none() && succ.is_none() {
            self.len = 0;
            return true;
        }
        let mut root = first;
        if self.parent(root).is_some() {
            root = self.root_of(root);
        }
        let too_small = self.right(root).is_none()
            || self.left(root).is_none()
            || self.left(root).and_then(|l| self.left(l)).is_none();
        if too_small {
            let mut order = Vec::with_capacity(self.len - 1);
            let mut cur = Some(first);
            while let Some(i) = cur {
                if i != p {
                    order.push((self.hash(i), self.value(i)));
                }
                cur = self.next(i);
            }
            self.nodes.clear();
            self.len = order.len();
            for (i, (hash, value)) in order.into_iter().enumerate() {
                self.nodes.push(Some(TreeNode {
                    hash,
                    value,
                    left: None,
                    right: None,
                    parent: None,
                    red: false,
                    prev: i.checked_sub(1),
                    next: None,
                }));
            }
            for i in 0..self.nodes.len() {
                if i + 1 < self.nodes.len() {
                    self.set_next(i, Some(i + 1));
                }
            }
            self.head = 0;
            return true;
        }
        let pl = self.left(p);
        let pr = self.right(p);
        let replacement;
        if let (Some(pl), Some(pr)) = (pl, pr) {
            let mut s = pr;
            while let Some(sl) = self.left(s) {
                s = sl;
            }
            let c = self.red(s);
            self.set_red(s, self.red(p));
            self.set_red(p, c);
            let sr = self.right(s);
            let pp = self.parent(p);
            if s == pr {
                self.set_parent(p, Some(s));
                self.set_right(s, Some(p));
            } else {
                let sp = self.parent(s);
                self.set_parent(p, sp);
                if let Some(sp) = sp {
                    if self.left(sp) == Some(s) {
                        self.set_left(sp, Some(p));
                    } else {
                        self.set_right(sp, Some(p));
                    }
                }
                self.set_right(s, Some(pr));
                self.set_parent(pr, Some(s));
            }
            self.set_left(p, None);
            self.set_right(p, sr);
            if let Some(sr) = sr {
                self.set_parent(sr, Some(p));
            }
            self.set_left(s, Some(pl));
            self.set_parent(pl, Some(s));
            self.set_parent(s, pp);
            if let Some(pp) = pp {
                if self.left(pp) == Some(p) {
                    self.set_left(pp, Some(s));
                } else {
                    self.set_right(pp, Some(s));
                }
            } else {
                root = s;
            }
            replacement = sr.unwrap_or(p);
        } else if let Some(pl) = pl {
            replacement = pl;
        } else if let Some(pr) = pr {
            replacement = pr;
        } else {
            replacement = p;
        }
        if replacement != p {
            let pp = self.parent(p);
            self.set_parent(replacement, pp);
            if let Some(pp) = pp {
                if self.left(pp) == Some(p) {
                    self.set_left(pp, Some(replacement));
                } else {
                    self.set_right(pp, Some(replacement));
                }
            } else {
                root = replacement;
                self.set_red(replacement, false);
            }
            self.set_left(p, None);
            self.set_right(p, None);
            self.set_parent(p, None);
        }
        let r = if self.red(p) {
            root
        } else {
            self.balance_deletion(root, Some(replacement))
        };
        if replacement == p {
            let pp = self.parent(p);
            self.set_parent(p, None);
            if let Some(pp) = pp {
                if self.left(pp) == Some(p) {
                    self.set_left(pp, None);
                } else if self.right(pp) == Some(p) {
                    self.set_right(pp, None);
                }
            }
        }
        self.move_root_to_front(r);
        self.nodes[p] = None;
        self.len -= 1;
        true
    }

    fn pop_first(&mut self) -> Option<T> {
        if self.len == 0 {
            return None;
        }
        let head = self.head;
        let value = self.value(head);
        self.remove(self.hash(head), &value);
        Some(value)
    }
}

/// `java.util.HashSet` (backed by `HashMap` with default load factor 0.75).
#[derive(Clone)]
pub struct JavaHashSet<T> {
    table: Vec<Bucket<T>>,
    len: usize,
    threshold: usize,
}

impl<T: JavaHash + PartialEq + Copy> Default for JavaHashSet<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T: JavaHash + PartialEq + Copy> JavaHashSet<T> {
    /// `new HashSet<>()`: the table is allocated on first insert with 16 buckets.
    pub fn new() -> Self {
        Self {
            table: Vec::new(),
            len: 0,
            threshold: 0,
        }
    }

    /// `new HashSet<>(initialCapacity)`.
    pub fn with_capacity(initial: usize) -> Self {
        let cap = initial.max(1).next_power_of_two();
        Self {
            table: Vec::new(),
            len: 0,
            threshold: cap,
        }
    }

    /// `new HashSet<>(collection)`.
    pub fn from_iter_java(items: impl IntoIterator<Item = T>, size: usize) -> Self {
        let mut set = Self::with_capacity(((size as f32 / 0.75) as usize + 1).max(16));
        for i in items {
            set.insert(i);
        }
        set
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    fn resize(&mut self) {
        let old_cap = self.table.len();
        let (new_cap, new_thr) = if old_cap > 0 {
            (old_cap * 2, (old_cap * 2) * 3 / 4)
        } else if self.threshold > 0 {
            (self.threshold, self.threshold * 3 / 4)
        } else {
            (16, 12)
        };
        let mut table: Vec<Bucket<T>> = (0..new_cap)
            .map(|_| Bucket::List(Vec::new()))
            .collect();
        let bit = old_cap;
        for (index, bucket) in std::mem::take(&mut self.table).into_iter().enumerate() {
            match bucket {
                Bucket::List(items) => {
                    if items.is_empty() {
                        continue;
                    }
                    let mut lo = Vec::new();
                    let mut hi = Vec::new();
                    for (h, v) in items {
                        if (h as usize) & bit == 0 {
                            lo.push((h, v));
                        } else {
                            hi.push((h, v));
                        }
                    }
                    if !lo.is_empty() {
                        table[index] = Bucket::List(lo);
                    }
                    if !hi.is_empty() {
                        table[index + bit] = Bucket::List(hi);
                    }
                }
                Bucket::Tree(tree) => {
                    if tree.len == 0 {
                        continue;
                    }
                    let order = tree.order();
                    let mut lo = Vec::new();
                    let mut hi = Vec::new();
                    for (h, v) in order {
                        if (h as usize) & bit == 0 {
                            lo.push((h, v));
                        } else {
                            hi.push((h, v));
                        }
                    }
                    if hi.is_empty() {
                        table[index] = Bucket::Tree(tree);
                    } else if lo.is_empty() {
                        table[index + bit] = Bucket::Tree(tree);
                    } else {
                        if lo.len() <= 6 {
                            table[index] = Bucket::List(lo);
                        } else {
                            let mut t = TreeBin::new();
                            t.treeify_order(lo);
                            table[index] = Bucket::Tree(t);
                        }
                        if hi.len() <= 6 {
                            table[index + bit] = Bucket::List(hi);
                        } else {
                            let mut t = TreeBin::new();
                            t.treeify_order(hi);
                            table[index + bit] = Bucket::Tree(t);
                        }
                    }
                }
            }
        }
        self.table = table;
        self.threshold = new_thr;
    }

    /// `add`; returns false when already present.
    pub fn insert(&mut self, value: T) -> bool {
        if self.table.is_empty() {
            self.resize();
        }
        let h = spread(value.java_hash());
        let n = self.table.len();
        let index = (h as usize) & (n - 1);
        let mut resize_before_insert = false;
        let inserted = match &mut self.table[index] {
            Bucket::List(items) => {
                if items.iter().any(|(bh, v)| *bh == h && *v == value) {
                    false
                } else {
                    items.push((h, value));
                    if items.len() > 8 {
                        if n < 64 {
                            resize_before_insert = true;
                        } else {
                            let order = std::mem::take(items);
                            let mut tree = TreeBin::new();
                            tree.treeify_order(order);
                            self.table[index] = Bucket::Tree(tree);
                        }
                    }
                    true
                }
            }
            Bucket::Tree(tree) => tree.insert(h, value),
        };
        if !inserted {
            return false;
        }
        if resize_before_insert {
            self.resize();
        }
        self.len += 1;
        if self.len > self.threshold {
            self.resize();
        }
        true
    }

    pub fn contains(&self, value: &T) -> bool {
        if self.table.is_empty() {
            return false;
        }
        let h = spread(value.java_hash());
        match &self.table[(h as usize) & (self.table.len() - 1)] {
            Bucket::List(items) => items.iter().any(|(bh, v)| *bh == h && *v == *value),
            Bucket::Tree(tree) => tree.find(h, value).is_some(),
        }
    }

    pub fn remove(&mut self, value: &T) -> bool {
        if self.table.is_empty() {
            return false;
        }
        let h = spread(value.java_hash());
        let n = self.table.len();
        let index = (h as usize) & (n - 1);
        let removed = match &mut self.table[index] {
            Bucket::List(items) => {
                if let Some(i) = items.iter().position(|(bh, v)| *bh == h && *v == *value) {
                    items.remove(i);
                    true
                } else {
                    false
                }
            }
            Bucket::Tree(tree) => tree.remove(h, value),
        };
        if removed {
            self.len -= 1;
        }
        removed
    }

    /// `iterator().next()` followed by `iterator.remove()`.
    pub fn pop_first(&mut self) -> Option<T> {
        for bucket in &mut self.table {
            match bucket {
                Bucket::List(items) => {
                    if !items.is_empty() {
                        let (_, v) = items.remove(0);
                        self.len -= 1;
                        return Some(v);
                    }
                }
                Bucket::Tree(tree) => {
                    if tree.len > 0 {
                        let v = tree.pop_first();
                        self.len -= 1;
                        return v;
                    }
                }
            }
        }
        None
    }

    /// Iteration in `HashMap` order.
    pub fn iter(&self) -> impl Iterator<Item = T> + '_ {
        self.table.iter().flat_map(|bucket| match bucket {
            Bucket::List(items) => items.iter().map(|(_, v)| *v).collect::<Vec<_>>(),
            Bucket::Tree(tree) => tree.order().into_iter().map(|(_, v)| v).collect(),
        })
    }

    pub fn to_vec(&self) -> Vec<T> {
        self.iter().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iteration_follows_java_hash_order() {
        let mut s = JavaHashSet::new();
        for p in [
            BlockPos::new(0, 0, 0),
            BlockPos::new(1, 0, 0),
            BlockPos::new(0, 1, 0),
            BlockPos::new(0, 0, 1),
        ] {
            s.insert(p);
        }
        let order: Vec<_> = s.iter().collect();
        assert_eq!(
            order,
            vec![
                BlockPos::new(0, 0, 0),
                BlockPos::new(1, 0, 0),
                BlockPos::new(0, 0, 1),
                BlockPos::new(0, 1, 0)
            ]
        );
    }
}
