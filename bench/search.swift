func find(_ xs: [Int], _ key: Int) -> Int {
  var lo = 0, hi = xs.count
  while lo < hi { let mid = lo + (hi - lo) / 2; if xs[mid] < key { lo = mid + 1 } else { hi = mid } }
  return lo < xs.count && xs[lo] == key ? lo : -1
}
func run() {
  let xs = (0..<1_000_000).map { $0 * 3 }
  var x = 1, hits = 0
  for _ in 0..<10_000_000 { x = (x * 1103515245 + 12345) % 2147483648; if find(xs, x % 3_000_000) >= 0 { hits += 1 } }
  print(hits)
}
run()
