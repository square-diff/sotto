fn find(xs: &[i64], key: i64) -> i64 {
    let (mut lo, mut hi) = (0, xs.len());
    while lo < hi { let mid = lo + (hi - lo) / 2; if xs[mid] < key { lo = mid + 1 } else { hi = mid } }
    if lo < xs.len() && xs[lo] == key { lo as i64 } else { -1 }
}
fn main() {
    let xs: Vec<i64> = (0..1_000_000).map(|i| i * 3).collect();
    let (mut x, mut hits) = (1i64, 0);
    for _ in 0..10_000_000 { x = (x * 1103515245 + 12345) % 2147483648; if find(&xs, x % 3_000_000) >= 0 { hits += 1 } }
    println!("{}", hits);
}
