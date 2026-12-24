m = {}; x = 42
for i in range(5000000):
    x = (x * 1103515245 + 12345) % 2147483648
    k = "w%d" % (x // 65536 % 20000); m[k] = m.get(k, 0) + 1
print(len(m), max(m.values()))
