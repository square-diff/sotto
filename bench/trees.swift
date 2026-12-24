indirect enum T { case leaf, node(T, T) }
func build(_ d: Int) -> T { d == 0 ? .node(.leaf, .leaf) : .node(build(d - 1), build(d - 1)) }
func count(_ t: T) -> Int { switch t { case .leaf: return 0; case let .node(l, r): return 1 + count(l) + count(r) } }
func run() { var s = 0; for _ in 0..<100 { s += count(build(16)) }; print(s) }
run()
