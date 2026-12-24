use std::collections::HashMap;
fn main() {
    let mut counts: HashMap<String, i64> = HashMap::new();
    let mut x: i64 = 42;
    for _ in 0..5_000_000 { x = (x * 1103515245 + 12345) % 2147483648; *counts.entry(format!("w{}", x / 65536 % 20000)).or_insert(0) += 1; }
    println!("{} {}", counts.len(), counts.values().max().unwrap());
}
