//! Sequence diffing: a longest common subsequence (Myers) and the diff3 split of
//! three versions into stable and unstable chunks.

use std::ops::Range;

/// Beyond this many differences the middle part is treated as entirely changed:
/// the trace of Myers' algorithm grows as D², and callers resolve unmatched
/// elements by key anyway.
const MAX_EDIT_DISTANCE: usize = 4000;

/// Pairs `(i, j)` with `a[i] == b[j]` forming a longest common subsequence, in
/// increasing order.
pub fn lcs_pairs<T: PartialEq>(a: &[T], b: &[T]) -> Vec<(usize, usize)> {
    let prefix = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let suffix = a[prefix..]
        .iter()
        .rev()
        .zip(b[prefix..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    let mut pairs: Vec<(usize, usize)> = (0..prefix).map(|i| (i, i)).collect();
    let (am, bm) = (&a[prefix..a.len() - suffix], &b[prefix..b.len() - suffix]);
    pairs.extend(
        myers(am, bm)
            .into_iter()
            .map(|(i, j)| (i + prefix, j + prefix)),
    );
    let (a_end, b_end) = (a.len() - suffix, b.len() - suffix);
    pairs.extend((0..suffix).map(|s| (a_end + s, b_end + s)));
    pairs
}

fn myers<T: PartialEq>(a: &[T], b: &[T]) -> Vec<(usize, usize)> {
    let (n, m) = (a.len() as isize, b.len() as isize);
    if n == 0 || m == 0 {
        return Vec::new();
    }
    let max = (n + m) as usize;
    let offset = max as isize + 1;
    let mut v = vec![0isize; 2 * max + 3];
    let mut trace: Vec<Vec<isize>> = Vec::new();
    let mut found = None;
    'outer: for d in 0..=max.min(MAX_EDIT_DISTANCE) as isize {
        trace.push(v.clone());
        let mut k = -d;
        while k <= d {
            let idx = (k + offset) as usize;
            let mut x = if k == -d || (k != d && v[idx - 1] < v[idx + 1]) {
                v[idx + 1]
            } else {
                v[idx - 1] + 1
            };
            let mut y = x - k;
            while x < n && y < m && a[x as usize] == b[y as usize] {
                x += 1;
                y += 1;
            }
            v[idx] = x;
            if x >= n && y >= m {
                found = Some(d);
                break 'outer;
            }
            k += 2;
        }
    }
    let Some(depth) = found else {
        return Vec::new();
    };
    let mut pairs = Vec::new();
    let (mut x, mut y) = (n, m);
    for d in (1..=depth).rev() {
        let v = &trace[d as usize];
        let k = x - y;
        let at = |k: isize| v[(k + offset) as usize];
        let prev_k = if k == -d || (k != d && at(k - 1) < at(k + 1)) {
            k + 1
        } else {
            k - 1
        };
        let prev_x = at(prev_k);
        let prev_y = prev_x - prev_k;
        while x > prev_x && y > prev_y {
            x -= 1;
            y -= 1;
            pairs.push((x as usize, y as usize));
        }
        x = prev_x;
        y = prev_y;
    }
    while x > 0 && y > 0 {
        x -= 1;
        y -= 1;
        pairs.push((x as usize, y as usize));
    }
    pairs.reverse();
    pairs
}

/// One chunk of a three-way comparison: an element equal in all three versions,
/// or ranges where at least one version differs from the base.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Chunk {
    Stable {
        b: usize,
        o: usize,
        t: usize,
    },
    Unstable {
        b: Range<usize>,
        o: Range<usize>,
        t: Range<usize>,
    },
}

/// Splits `base`, `ours` and `theirs` into diff3 chunks, in order.
pub fn diff3<T: PartialEq>(base: &[T], ours: &[T], theirs: &[T]) -> Vec<Chunk> {
    let mut mo = vec![None; base.len()];
    for (i, j) in lcs_pairs(base, ours) {
        mo[i] = Some(j);
    }
    let mut mt = vec![None; base.len()];
    for (i, k) in lcs_pairs(base, theirs) {
        mt[i] = Some(k);
    }
    let mut chunks = Vec::new();
    let (mut i, mut j, mut k) = (0, 0, 0);
    loop {
        // The next base element matched in both versions at or after the cursors.
        let next = (i..base.len()).find_map(|ii| match (mo[ii], mt[ii]) {
            (Some(jj), Some(kk)) if jj >= j && kk >= k => Some((ii, jj, kk)),
            _ => None,
        });
        match next {
            Some((ii, jj, kk)) if ii == i && jj == j && kk == k => {
                chunks.push(Chunk::Stable { b: i, o: j, t: k });
                i += 1;
                j += 1;
                k += 1;
            }
            Some((ii, jj, kk)) => {
                chunks.push(Chunk::Unstable {
                    b: i..ii,
                    o: j..jj,
                    t: k..kk,
                });
                (i, j, k) = (ii, jj, kk);
            }
            None => {
                if i < base.len() || j < ours.len() || k < theirs.len() {
                    chunks.push(Chunk::Unstable {
                        b: i..base.len(),
                        o: j..ours.len(),
                        t: k..theirs.len(),
                    });
                }
                break;
            }
        }
    }
    chunks
}

/// Merges lines three-way, comparing them by `key` and taking the text of the
/// side that changed. `None` when both sides changed the same place differently.
pub fn merge_lines<K: PartialEq>(
    base: &[String],
    ours: &[String],
    theirs: &[String],
    key: impl Fn(&str) -> K,
) -> Option<Vec<String>> {
    let (kb, ko, kt): (Vec<K>, Vec<K>, Vec<K>) = (
        base.iter().map(|l| key(l)).collect(),
        ours.iter().map(|l| key(l)).collect(),
        theirs.iter().map(|l| key(l)).collect(),
    );
    let mut out = Vec::new();
    for chunk in diff3(&kb, &ko, &kt) {
        match chunk {
            Chunk::Stable { o, .. } => out.push(ours[o].clone()),
            Chunk::Unstable { b, o, t } => {
                if ko[o.clone()] == kb[b.clone()] || ko[o.clone()] == kt[t.clone()] {
                    out.extend_from_slice(&theirs[t]);
                } else if kt[t.clone()] == kb[b] {
                    out.extend_from_slice(&ours[o]);
                } else {
                    return None;
                }
            }
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lcs_len(a: &str, b: &str) -> usize {
        let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
        let pairs = lcs_pairs(&a, &b);
        for w in pairs.windows(2) {
            assert!(w[0].0 < w[1].0 && w[0].1 < w[1].1);
        }
        for &(i, j) in &pairs {
            assert_eq!(a[i], b[j]);
        }
        pairs.len()
    }

    #[test]
    fn lcs_is_longest() {
        assert_eq!(lcs_len("ABCABBA", "CBABAC"), 4);
        assert_eq!(lcs_len("", "abc"), 0);
        assert_eq!(lcs_len("abc", "abc"), 3);
        assert_eq!(lcs_len("xabcx", "yabcy"), 3);
    }

    fn v(s: &str) -> Vec<String> {
        s.split(' ')
            .filter(|w| !w.is_empty())
            .map(String::from)
            .collect()
    }

    #[test]
    fn lines_merge_takes_each_sides_change() {
        let m = merge_lines(&v("a b c d"), &v("a B c d"), &v("a b c D"), |l| {
            l.to_string()
        });
        assert_eq!(m, Some(v("a B c D")));
    }

    #[test]
    fn lines_merge_reports_overlapping_changes() {
        assert_eq!(
            merge_lines(&v("a b c"), &v("a X c"), &v("a Y c"), |l| l.to_string()),
            None
        );
        assert_eq!(
            merge_lines(&v("a b c"), &v("a X c"), &v("a X c"), |l| l.to_string()),
            Some(v("a X c"))
        );
    }
}
