import java.util.*;
class words { public static void main(String[] a) {
  HashMap<String, Integer> m = new HashMap<>(); long x = 42;
  for (int i = 0; i < 5000000; i++) { x = (x * 1103515245 + 12345) % 2147483648L; m.merge("w" + (x / 65536 % 20000), 1, Integer::sum); }
  System.out.println(m.size() + " " + Collections.max(m.values())); } }
