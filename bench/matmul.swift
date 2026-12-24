func make(_ n: Int, _ s: Double) -> [[Double]] {
  var m = [[Double]](repeating: [Double](repeating: 0, count: n), count: n)
  for i in 0..<n { for j in 0..<n { m[i][j] = s * Double(i - j) * Double(i + j) } }
  return m
}
func run() {
  let n = 600, a = make(n, 0.5), b = make(n, 0.25)
  var c = [[Double]](repeating: [Double](repeating: 0, count: n), count: n)
  for i in 0..<n { for k in 0..<n { let x = a[i][k]; for j in 0..<n { c[i][j] += x * b[k][j] } } }
  print(c[n / 2][n / 2])
}
run()
