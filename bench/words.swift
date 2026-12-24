func run() {
  var m: [String: Int] = [:], x = 42
  for _ in 0..<5_000_000 { x = (x * 1103515245 + 12345) % 2147483648; m["w\(x / 65536 % 20000)", default: 0] += 1 }
  print(m.count, m.values.max()!)
}
run()
