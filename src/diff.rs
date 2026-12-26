// Which lines of a text are still there in the next one, and which parts are different. The shortest way (Myers, 1986)

const FAR: usize = 1200; // more different lines than this, and the whole middle counts as different

type Part = (usize, usize, usize, usize); // from and to in the old text, and in the new one

// the lines that are still there, before and now. And the parts that are different
pub fn moved(old: &[String], new: &[String]) -> (Vec<(usize, usize)>, Vec<Part>) {
    let start = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let end = old[start..].iter().rev().zip(new[start..].iter().rev()).take_while(|(a, b)| a == b).count();
    let (a, b) = (&old[start..old.len() - end], &new[start..new.len() - end]);
    let mut stay: Vec<(usize, usize)> = (0..start).map(|n| (n, n)).collect();
    stay.extend(common(a, b).unwrap_or_default().into_iter().map(|(x, y)| (start + x, start + y)));
    stay.extend((0..end).map(|n| (old.len() - end + n, new.len() - end + n)));
    let (mut i, mut j, mut parts) = (0, 0, Vec::new());
    for &(x, y) in stay.iter().chain([&(old.len(), new.len())]) {
        if x > i || y > j { parts.push((i, x, j, y)); }
        (i, j) = (x + 1, y + 1);
    }
    (stay, parts)
}

// the lines that stay, in both. None: too different
fn common(a: &[String], b: &[String]) -> Option<Vec<(usize, usize)>> {
    if a.is_empty() || b.is_empty() { return Some(Vec::new()) }
    let (n, m) = (a.len() as isize, b.len() as isize);
    let most = (a.len() + b.len()).min(FAR);
    let middle = most as isize + 1;
    let mut far = vec![0isize; 2 * most + 3]; // for each diagonal: how far we got in `a`
    let mut trace: Vec<Vec<isize>> = Vec::new();
    for d in 0..=most as isize {
        trace.push(far[(middle - d - 1) as usize..=(middle + d + 1) as usize].to_vec());
        for k in (-d..=d).step_by(2) {
            let at = (middle + k) as usize;
            let mut x = if k == -d || (k != d && far[at - 1] < far[at + 1]) { far[at + 1] } else { far[at - 1] + 1 };
            while x < n && x - k < m && x >= 0 && x - k >= 0 && a[x as usize] == b[(x - k) as usize] { x += 1; }
            far[at] = x;
            if x >= n && x - k >= m { return Some(walk_back(&trace, n, m)) }
        }
    }
    None
}
fn walk_back(trace: &[Vec<isize>], n: isize, m: isize) -> Vec<(usize, usize)> {
    let (mut x, mut y) = (n, m);
    let mut stay = Vec::new();
    for (d, far) in trace.iter().enumerate().rev() {
        let d = d as isize;
        let k = x - y;
        let get = |k: isize| far[(k + d + 1) as usize];
        let from = if k == -d || (k != d && get(k - 1) < get(k + 1)) { k + 1 } else { k - 1 };
        let px = if d == 0 { 0 } else { get(from) };
        let py = if d == 0 { 0 } else { px - from };
        while x > px && y > py { x -= 1; y -= 1; stay.push((x as usize, y as usize)); }
        (x, y) = (px, py);
    }
    stay.reverse();
    stay
}

// which lines are new, and which ones were there before: right above that line
pub type Lines = (Vec<usize>, Vec<(usize, Vec<String>)>);
pub fn by_lines(old: &[String], new: &[String]) -> Lines {
    let (mut changed, mut removed) = (Vec::new(), Vec::new());
    for (from, to, first, end) in moved(old, new).1 {
        if to > from { removed.push((first, old[from..to].to_vec())); }
        changed.extend(first..end);
    }
    (changed, removed)
}
