fn make(n: usize, s: f64) -> Vec<Vec<f64>> {
    let mut m = vec![vec![0.0; n]; n];
    for i in 0..n { for j in 0..n { m[i][j] = s * (i as f64 - j as f64) * (i + j) as f64; } }
    m
}
fn main() {
    let n = 600;
    let (a, b) = (make(n, 0.5), make(n, 0.25));
    let mut c = vec![vec![0.0; n]; n];
    for i in 0..n { for k in 0..n { let x = a[i][k]; for j in 0..n { c[i][j] += x * b[k][j]; } } }
    println!("{}", c[n / 2][n / 2]);
}
