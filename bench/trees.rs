struct T { l: Option<Box<T>>, r: Option<Box<T>> }
fn build(d: i32) -> Option<Box<T>> { Some(Box::new(if d == 0 { T { l: None, r: None } } else { T { l: build(d - 1), r: build(d - 1) } })) }
fn count(t: &Option<Box<T>>) -> i64 { match t { None => 0, Some(t) => 1 + count(&t.l) + count(&t.r) } }
fn main() { let mut s = 0; for _ in 0..100 { s += count(&build(16)); } println!("{}", s); }
