func run() {
  let n = 50_000_000
  var c = [Bool](repeating: false, count: n + 1), count = 0
  for i in 2...n where !c[i] { count += 1; var j = i * i; while j <= n { c[j] = true; j += i } }
  print(count)
}
run()
