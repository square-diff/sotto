//! A small prover for facts about integers, lengths and array elements.
//!
//! It works on values, not variables: a value never changes, so a fact about one stays true.
//! The generator (gen.rs) tracks which value each variable holds at each point.
//! Every value is a `Lin`: a sum of unknowns with integer factors, plus a constant.
//! Arrays, strings and structs are single unknowns, described by a `Def` where one is known.
//!
//! It may fail to prove something true, but must never prove something false: checks are left
//! out of the program on its word. When a limit is reached, it answers "not proved".
//! `sotto --doubt` keeps every check and reports a proved one that fails.

use std::collections::{BTreeMap, HashMap, HashSet};

pub type Id = u32;
/// A lower and an upper limit.
pub type Range = Option<(i128, i128)>;
/// What an array element can be: a number, or a struct with number fields.
#[derive(Clone, Debug, Default)]
pub struct Kind {
    pub range: Range,
    pub fields: Vec<(usize, Range)>,
}
pub const INT: Range = Some((i64::MIN as i128, i64::MAX as i128));
pub const BIT: Range = Some((0, 1));

/// Larger numbers are given up on, so that sums and products of them fit in an `i128`.
const LIMIT: i128 = 1 << 80;
const MAX_TERMS: usize = 12;
const MAX_COND: usize = 64;
const MAX_FACTS: usize = 48;
const MAX_SPLITS: usize = 10;
const MAX_ROWS: usize = 400;
/// Times that an `all` is used for one index, in one proof.
const MAX_USES: usize = 40;
/// Work allowed per function, in rows looked at. About a second.
const BUDGET: usize = 20_000_000;

#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub struct Lin {
    /// Sorted by unknown; no factor is zero.
    t: Vec<(Id, i128)>,
    k: i128,
}

impl Lin {
    pub fn int(k: i128) -> Lin {
        Lin { t: vec![], k }
    }
    fn var(id: Id) -> Lin {
        Lin { t: vec![(id, 1)], k: 0 }
    }
    pub fn constant(&self) -> Option<i128> {
        if self.t.is_empty() { Some(self.k) } else { None }
    }
    /// The unknown this is, if it is exactly one.
    fn id(&self) -> Option<Id> {
        match &self.t[..] {
            [(id, 1)] if self.k == 0 => Some(*id),
            _ => None,
        }
    }
    /// `self * m + o * n`, unless the numbers get too large.
    fn mix(&self, m: i128, o: &Lin, n: i128) -> Option<Lin> {
        let small = |x: i128| if x.abs() < LIMIT { Some(x) } else { None };
        let part = |a: i128, b: i128| small(a.checked_mul(m)?.checked_add(b.checked_mul(n)?)?);
        let mut t = Vec::with_capacity(self.t.len() + o.t.len());
        let (mut i, mut j) = (0, 0);
        while i < self.t.len() || j < o.t.len() {
            let a = self.t.get(i).map_or(Id::MAX, |x| x.0);
            let b = o.t.get(j).map_or(Id::MAX, |x| x.0);
            let id = a.min(b);
            let (mut x, mut y) = (0, 0);
            if a == id {
                x = self.t[i].1;
                i += 1;
            }
            if b == id {
                y = o.t[j].1;
                j += 1;
            }
            let f = part(x, y)?;
            if f != 0 {
                t.push((id, f));
            }
        }
        Some(Lin { t, k: part(self.k, o.k)? })
    }
}

/// A statement about values.
#[derive(Clone, Debug, PartialEq)]
pub enum Cond {
    /// The sum is zero or more.
    Ge(Lin),
    /// All of them; none means true.
    And(Vec<Cond>),
    /// At least one of them; none means false.
    Or(Vec<Cond>),
    All(Box<Each>),
    /// There is one for which it is true.
    One(Box<Each>),
}
use Cond::*;

/// `body` for every `i` from `lo` up to but not including `hi`.
#[derive(Clone, Debug, PartialEq)]
pub struct Each {
    i: Id,
    lo: Lin,
    hi: Lin,
    body: Cond,
}
impl Each {
    fn not(&self) -> Box<Each> {
        Box::new(Each { body: self.body.not(), ..self.clone() })
    }
}

pub const NEVER: Cond = Or(vec![]);

impl Cond {
    pub fn not(&self) -> Cond {
        match self {
            // Integers: not (x >= 0) is -x - 1 >= 0.
            Ge(l) => Ge(Lin { t: l.t.iter().map(|(i, f)| (*i, -f)).collect(), k: -l.k - 1 }),
            And(a) => Or(a.iter().map(Cond::not).collect()),
            Or(a) => And(a.iter().map(Cond::not).collect()),
            All(e) => One(e.not()),
            One(e) => All(e.not()),
        }
    }
    fn size(&self) -> usize {
        match self {
            Ge(_) => 1,
            And(a) | Or(a) => 1 + a.iter().map(Cond::size).sum::<usize>(),
            All(e) | One(e) => 1 + e.body.size(),
        }
    }
    fn each(&self, f: &mut dyn FnMut(Id)) {
        match self {
            Ge(l) => l.t.iter().for_each(|t| f(t.0)),
            And(a) | Or(a) => a.iter().for_each(|c| c.each(f)),
            All(e) | One(e) => {
                e.lo.t.iter().chain(&e.hi.t).for_each(|t| f(t.0));
                e.body.each(f);
            }
        }
    }
    fn has_all(&self) -> bool {
        match self {
            Ge(_) => false,
            And(a) | Or(a) => a.iter().any(Cond::has_all),
            All(_) | One(_) => true,
        }
    }
}

/// What is known about how an array, string, struct or optional was made.
#[derive(Clone)]
enum Def {
    Struct(Vec<Lin>),
    Repeat(Lin),
    Items(Vec<Lin>),
    /// The array, with one element replaced.
    Store(Lin, Lin, Lin),
    Push(Lin, Lin),
    /// The start of an array, or a slice of it from an index.
    Part(Lin, Lin),
    Text(Vec<u8>),
    /// An optional or result: whether it holds a value, and which.
    Maybe(Cond, Option<Lin>),
}

#[derive(Default)]
pub struct Prover {
    ranges: Vec<Range>,
    terms: HashMap<(&'static str, Vec<Lin>), Id>,
    /// The same, the other way round.
    made: HashMap<Id, (&'static str, Vec<Lin>)>,
    /// For unknown elements that are structs.
    kinds: HashMap<Id, Kind>,
    /// The `i` of each `all` that an unknown is made from.
    binds: HashMap<Id, Vec<Id>>,
    /// For each unknown, the newest one it is made from that nothing describes.
    newest: Vec<Id>,
    defs: HashMap<Id, Def>,
    lens: HashMap<Id, Lin>,
    bools: HashMap<Id, Cond>,
    texts: HashMap<Vec<u8>, Lin>,
    /// True of an unknown wherever it appears.
    axioms: HashMap<Id, Vec<Cond>>,
    /// True at the current point of the program.
    pub facts: Vec<Cond>,
    work: usize,
    /// Also set while making a statement that is remembered: nothing may rely on the current facts.
    proving: bool,
    /// Prove nothing, for a function whose proofs nobody will see.
    pub off: bool,
}

impl Prover {
    pub fn fresh(&mut self, r: Range) -> Lin {
        self.ranges.push(r);
        let id = self.ranges.len() as Id - 1;
        self.newest.push(id);
        Lin::var(id)
    }
    /// The value of a function of values: the same arguments always give the same unknown.
    pub fn term(&mut self, f: &'static str, args: Vec<Lin>, r: Range) -> Lin {
        self.term_new(f, args, r).0
    }
    fn term_new(&mut self, f: &'static str, args: Vec<Lin>, r: Range) -> (Lin, bool) {
        if let Some(id) = self.terms.get(&(f, args.clone())) {
            return (Lin::var(*id), false);
        }
        let v = self.fresh(r);
        let parts = || args.iter().flat_map(|l| l.t.iter().map(|t| t.0));
        let mut binds: Vec<Id> = parts().filter_map(|id| self.binds.get(&id)).flatten().copied().collect();
        binds.sort_unstable();
        binds.dedup();
        let id = v.t[0].0;
        self.newest[id as usize] = parts().map(|id| self.newest[id as usize]).max().unwrap_or(0);
        if !binds.is_empty() {
            self.binds.insert(id, binds);
        }
        self.made.insert(id, (f, args.clone()));
        self.terms.insert((f, args), v.t[0].0);
        (v, true)
    }
    fn define(&mut self, d: Def, len: Option<Lin>) -> Lin {
        let v = self.fresh(None);
        self.defs.insert(v.t[0].0, d);
        if let Some(l) = len {
            self.lens.insert(v.t[0].0, l);
        }
        v
    }
    fn def(&self, v: &Lin) -> Option<Def> {
        self.defs.get(&v.id()?).cloned()
    }
    fn axiom(&mut self, of: &Lin, c: Cond) {
        if let Some(id) = of.id() {
            self.axioms.entry(id).or_default().push(c);
        }
    }

    // ------------------------------------------------------------ values

    /// `a * m + b * n`, exactly; `None` when it is too large to follow.
    pub fn mix(&self, a: &Lin, m: i128, b: &Lin, n: i128) -> Option<Lin> {
        a.mix(m, b, n).filter(|l| l.t.len() <= MAX_TERMS)
    }
    pub fn plus(&mut self, a: &Lin, b: &Lin) -> Lin {
        let sum = self.mix(a, 1, b, 1);
        sum.unwrap_or_else(|| self.fresh(None))
    }
    pub fn times(&mut self, a: &Lin, b: &Lin) -> Lin {
        for (x, y) in [(a, b), (b, a)] {
            if let Some(k) = x.constant() {
                if let Some(l) = self.mix(y, k, &Lin::default(), 0) {
                    return l;
                }
            }
        }
        let (a, b) = if a <= b { (a, b) } else { (b, a) };
        let (m, new) = self.term_new("*", vec![a.clone(), b.clone()], None);
        if new {
            let zero = Lin::default();
            let c = Or(vec![self.lt(a, &zero), self.lt(b, &zero), self.le(&zero, &m)]);
            self.axiom(&m, c);
        }
        m
    }
    /// Division that rounds to zero, and its remainder.
    pub fn divide(&mut self, a: &Lin, b: &Lin) -> (Lin, Lin) {
        let zero = Lin::default();
        let (q, new) = self.term_new("/", vec![a.clone(), b.clone()], INT);
        if let Some(k) = b.constant().filter(|k| *k > 0) {
            let r = match self.mix(a, 1, &q, -k) {
                Some(r) => r,
                None => return (q, self.fresh(INT)),
            };
            if new {
                let top = Lin::int(k - 1);
                let up = And(vec![self.le(&zero, a), self.le(&zero, &r), self.le(&r, &top)]);
                let low = Lin::int(1 - k);
                let down = And(vec![self.lt(a, &zero), self.le(&low, &r), self.le(&r, &zero)]);
                self.axiom(&q, Or(vec![up, down]));
            }
            return (q, r);
        }
        let r = self.term("%", vec![a.clone(), b.clone()], INT);
        if new {
            let odd = [self.lt(a, &zero), self.le(b, &zero)];
            let mut c = odd.to_vec();
            c.push(And(vec![self.le(&zero, &q), self.le(&q, a)]));
            self.axiom(&q, Or(c));
            let mut c = odd.to_vec();
            c.push(And(vec![self.le(&zero, &r), self.lt(&r, b), self.le(&r, a)]));
            self.axiom(&r, Or(c));
        }
        (q, r)
    }
    /// `a >> n`, which rounds down.
    pub fn shift(&mut self, a: &Lin, n: &Lin) -> Lin {
        let (q, new) = self.term_new(">>", vec![a.clone(), n.clone()], INT);
        if let (true, Some(n @ 0..=62)) = (new, n.constant()) {
            if let Some(r) = self.mix(a, 1, &q, -(1 << n)) {
                let c = And(vec![self.le(&Lin::default(), &r), self.lt(&r, &Lin::int(1 << n))]);
                self.axiom(&q, c);
            }
        }
        q
    }
    /// `a & b`: no more than either side that is not negative.
    pub fn mask(&mut self, a: &Lin, b: &Lin) -> Lin {
        let (m, new) = self.term_new("&", vec![a.clone(), b.clone()], INT);
        if new {
            let zero = Lin::default();
            for x in [a, b] {
                let c = Or(vec![self.lt(x, &zero), And(vec![self.le(&zero, &m), self.le(&m, x)])]);
                self.axiom(&m, c);
            }
        }
        m
    }
    pub fn least(&mut self, a: &Lin, b: &Lin) -> Lin {
        let (m, new) = self.term_new("min", vec![a.clone(), b.clone()], INT);
        if new {
            let c = And(vec![self.le(&m, a), self.le(&m, b), Or(vec![self.eq(&m, a), self.eq(&m, b)])]);
            self.axiom(&m, c);
        }
        m
    }
    pub fn most(&mut self, a: &Lin, b: &Lin) -> Lin {
        let (m, new) = self.term_new("max", vec![a.clone(), b.clone()], INT);
        if new {
            let c = And(vec![self.le(a, &m), self.le(b, &m), Or(vec![self.eq(&m, a), self.eq(&m, b)])]);
            self.axiom(&m, c);
        }
        m
    }

    /// `max` is the largest length any value of this type can have.
    pub fn len(&mut self, v: &Lin, max: i128) -> Lin {
        match v.id().and_then(|id| self.lens.get(&id)) {
            Some(l) => l.clone(),
            None => self.term("len", vec![v.clone()], Some((0, max))),
        }
    }
    pub fn elem(&mut self, v: &Lin, i: &Lin, r: &Kind) -> Lin {
        match self.def(v) {
            Some(Def::Repeat(x)) => return x,
            Some(Def::Items(all)) => {
                if let Some(x) = i.constant().and_then(|k| all.get(usize::try_from(k).ok()?)) {
                    return x.clone();
                }
                return self.listed(v, i, r, &all);
            }
            Some(Def::Text(b)) => {
                if let Some(x) = i.constant().and_then(|k| b.get(usize::try_from(k).ok()?)) {
                    return Lin::int(*x as i128);
                }
            }
            Some(Def::Store(a, j, x)) => {
                let d = self.mix(i, 1, &j, -1).and_then(|d| d.constant());
                if d == Some(0) {
                    return x;
                }
                let (before, after) = (self.lt(i, &j), self.lt(&j, i));
                if d.is_some() || self.plainly(&before) || self.plainly(&after) {
                    return self.elem(&a, i, r);
                }
                return self.either(v, i, r, &a, &j, &x);
            }
            Some(Def::Push(a, x)) => {
                if let Some(n) = v.id().and_then(|id| self.lens.get(&id)).cloned() {
                    let last = self.mix(&n, 1, &Lin::int(1), -1);
                    if last.as_ref() == Some(i) {
                        return x;
                    }
                    if let Some(last) = last {
                        let before = self.lt(i, &last);
                        if self.plainly(&before) {
                            return self.elem(&a, i, r);
                        }
                        return self.either(v, i, r, &a, &last, &x);
                    }
                }
            }
            Some(Def::Part(a, from)) => {
                if let Some(j) = self.mix(i, 1, &from, 1) {
                    return self.elem(&a, &j, r);
                }
            }
            _ => {}
        }
        self.unknown_elem(v, i, r).0
    }
    fn unknown_elem(&mut self, v: &Lin, i: &Lin, r: &Kind) -> (Lin, bool) {
        let (e, new) = self.term_new("elem", vec![v.clone(), i.clone()], r.range);
        if new && !r.fields.is_empty() {
            self.kinds.insert(e.t[0].0, r.clone());
        }
        (e, new)
    }
    /// That two elements are the same, as far as numbers go.
    fn alike(&mut self, a: &Lin, b: &Lin, r: &Kind) -> Cond {
        if r.range.is_some() {
            return self.eq(a, b);
        }
        let mut all = vec![];
        for (n, r) in &r.fields {
            let (x, y) = (self.field(a, *n, *r), self.field(b, *n, *r));
            all.push(self.eq(&x, &y));
        }
        And(all)
    }
    /// An element of an array that was written out, at an index nobody knows.
    fn listed(&mut self, v: &Lin, i: &Lin, r: &Kind, all: &[Lin]) -> Lin {
        let (e, new) = self.unknown_elem(v, i, r);
        if new && all.len() <= 8 {
            let mut c = vec![self.lt(i, &Lin::default()), self.le(&Lin::int(all.len() as i128), i)];
            for (n, x) in all.iter().enumerate() {
                c.push(And(vec![self.eq(i, &Lin::int(n as i128)), self.alike(&e, x, r)]));
            }
            self.axiom(&e, Or(c));
        }
        e
    }
    /// The array that an unknown is an element of, or a field of an element.
    fn array_of(&self, id: Id) -> Option<Id> {
        match self.made.get(&id)? {
            ("field", a) => self.place_of(a[0].id()?)?.0.id(),
            _ => self.place_of(id)?.0.id(),
        }
    }
    /// Which array and index an unknown element is.
    fn place_of(&self, id: Id) -> Option<(&Lin, &Lin)> {
        match self.made.get(&id) {
            Some(("elem", a)) => Some((&a[0], &a[1])),
            _ => None,
        }
    }
    /// `v[i]`, where `v` is `a` with `x` at `j`, and nobody knows whether `i` is `j`.
    fn either(&mut self, v: &Lin, i: &Lin, r: &Kind, a: &Lin, j: &Lin, x: &Lin) -> Lin {
        let (e, new) = self.unknown_elem(v, i, r);
        if new && (r.range.is_some() || !r.fields.is_empty()) {
            // This is remembered for good, so it must not rely on what is known only here.
            let outer = std::mem::replace(&mut self.proving, true);
            let old = self.elem(a, i, r);
            self.proving = outer;
            let hit = And(vec![self.eq(i, j), self.alike(&e, x, r)]);
            let miss = And(vec![self.eq(i, j).not(), self.alike(&e, &old, r)]);
            self.axiom(&e, Or(vec![hit, miss]));
        }
        e
    }
    pub fn field(&mut self, v: &Lin, n: usize, r: Range) -> Lin {
        match self.def(v) {
            Some(Def::Struct(all)) => all[n].clone(),
            _ => self.term("field", vec![v.clone(), Lin::int(n as i128)], r),
        }
    }
    pub fn structure(&mut self, fields: Vec<Lin>) -> Lin {
        self.define(Def::Struct(fields), None)
    }
    pub fn items(&mut self, all: Vec<Lin>) -> Lin {
        let n = Lin::int(all.len() as i128);
        self.define(Def::Items(all), Some(n))
    }
    pub fn repeat(&mut self, x: Lin, n: Lin) -> Lin {
        self.define(Def::Repeat(x), Some(n))
    }
    pub fn store(&mut self, a: Lin, i: Lin, x: Lin, max: i128) -> Lin {
        let n = self.len(&a, max);
        self.define(Def::Store(a, i, x), Some(n))
    }
    pub fn push(&mut self, a: Lin, x: Lin, max: i128) -> Lin {
        let n = self.len(&a, max);
        let n = self.plus(&n, &Lin::int(1));
        self.define(Def::Push(a, x), Some(n))
    }
    /// `a[from..to]`.
    pub fn part(&mut self, a: Lin, from: Lin, to: &Lin) -> Lin {
        let n = self.mix(to, 1, &from, -1);
        self.define(Def::Part(a, from), n)
    }
    /// The array left by `pop`, and whether there was something to take.
    pub fn popped(&mut self, a: Lin, max: i128) -> (Lin, Cond) {
        let (zero, one) = (Lin::default(), Lin::int(1));
        let n = self.len(&a, max);
        let left = self.fresh(Some((0, max)));
        let less = self.mix(&n, 1, &one, -1).unwrap_or_else(|| left.clone());
        let some = self.le(&one, &n);
        let c = Or(vec![
            And(vec![some.clone(), self.eq(&left, &less)]),
            And(vec![self.eq(&n, &zero), self.eq(&left, &zero)]),
        ]);
        self.axiom(&left, c);
        (self.define(Def::Part(a, zero), Some(left)), some)
    }
    pub fn text(&mut self, b: &[u8]) -> Lin {
        if let Some(v) = self.texts.get(b) {
            return v.clone();
        }
        let v = self.define(Def::Text(b.to_vec()), Some(Lin::int(b.len() as i128)));
        self.texts.insert(b.to_vec(), v.clone());
        v
    }
    /// An optional that holds `x` when `some` is true.
    pub fn maybe(&mut self, some: Cond, x: Lin) -> Lin {
        self.define(Def::Maybe(some, Some(x)), None)
    }
    pub fn optional(&mut self, x: Option<Lin>) -> Lin {
        let some = if x.is_some() { And(vec![]) } else { NEVER };
        self.define(Def::Maybe(some, x), None)
    }
    /// Whether an optional holds a value, as a bool.
    pub fn has(&mut self, v: &Lin) -> Lin {
        match self.def(v) {
            Some(Def::Maybe(some, _)) => self.bool(some),
            _ => self.term("has", vec![v.clone()], BIT),
        }
    }
    pub fn inside(&mut self, v: &Lin, r: Range) -> Lin {
        match self.def(v) {
            Some(Def::Maybe(_, Some(x))) => x,
            _ => self.term("val", vec![v.clone()], r),
        }
    }
    /// A new array or string that is only known by its length.
    pub fn sized(&mut self, n: Lin) -> Lin {
        let v = self.fresh(None);
        self.lens.insert(v.t[0].0, n);
        v
    }
    /// Limits a value for good, such as what `find` returns.
    pub fn within(&mut self, v: &Lin, from: &Lin, to: &Lin) {
        let c = And(vec![self.le(from, v), self.le(v, to)]);
        self.axiom(v, c);
    }

    // ------------------------------------------------------------ statements

    /// `b - a - k >= 0`, or something unknown when that is too large to follow.
    fn above(&mut self, a: &Lin, b: &Lin, k: i128) -> Cond {
        match self.mix(b, 1, a, -1) {
            Some(mut l) => {
                l.k -= k;
                Ge(l)
            }
            None => self.unknown(),
        }
    }
    pub fn le(&mut self, a: &Lin, b: &Lin) -> Cond {
        self.above(a, b, 0)
    }
    pub fn lt(&mut self, a: &Lin, b: &Lin) -> Cond {
        self.above(a, b, 1)
    }
    pub fn eq(&mut self, a: &Lin, b: &Lin) -> Cond {
        And(vec![self.le(a, b), self.le(b, a)])
    }
    fn unknown(&mut self) -> Cond {
        let b = self.fresh(BIT);
        self.truth(&b)
    }
    /// The statement that a bool is true.
    pub fn truth(&mut self, b: &Lin) -> Cond {
        match b.id().and_then(|id| self.bools.get(&id)) {
            Some(c) => c.clone(),
            None => self.above(&Lin::default(), b, 1),
        }
    }
    /// The bool that is true when `c` is.
    pub fn bool(&mut self, c: Cond) -> Lin {
        let b = self.fresh(BIT);
        if c.size() <= MAX_COND {
            self.bools.insert(b.t[0].0, c);
        }
        b
    }
    /// `==` on values that are not numbers. Equal arrays and strings are equally long.
    pub fn same(&mut self, a: &Lin, b: &Lin, max_len: Option<i128>) -> Cond {
        let (x, y) = if a <= b { (a, b) } else { (b, a) };
        let (e, new) = self.term_new("==", vec![x.clone(), y.clone()], BIT);
        let c = self.truth(&e);
        if let (true, Some(max)) = (new, max_len) {
            let (m, n) = (self.len(a, max), self.len(b, max));
            let equal = self.eq(&m, &n);
            self.axiom(&e, Or(vec![c.not(), equal]));
        }
        c
    }

    pub fn assume(&mut self, c: Cond) {
        match c {
            And(all) => all.into_iter().for_each(|c| self.assume(c)),
            Ge(l) if l.constant().map_or(false, |k| k >= 0) => {}
            c => self.facts.push(c),
        }
    }

    pub fn exhausted(&self) -> bool {
        self.off || self.work > BUDGET
    }

    // ------------------------------------------------------------ every element

    /// Starts an `all`: the number that stands for any index from `lo` to `hi`.
    pub fn any_index(&mut self, lo: &Lin, hi: &Lin) -> Lin {
        let i = self.fresh(INT);
        let id = i.t[0].0;
        self.binds.insert(id, vec![id]);
        self.newest[id as usize] = 0;
        let c = And(vec![self.le(lo, &i), self.lt(&i, hi)]);
        self.assume(c);
        i
    }
    /// Every one of the first `n` elements of two arrays is the same number.
    pub fn same_items(&mut self, a: &Lin, b: &Lin, n: Lin, r: &Kind) -> Cond {
        let (mark, zero) = (self.facts.len(), Lin::default());
        let i = self.any_index(&zero, &n);
        let (x, y) = (self.elem(a, &i, r), self.elem(b, &i, r));
        self.facts.truncate(mark);
        let same = self.alike(&x, &y, r);
        self.all(&i, zero, n, same)
    }
    /// Ends an `all`. A body with parts that nothing describes says nothing for other indexes.
    pub fn all(&mut self, i: &Lin, lo: Lin, hi: Lin, body: Cond) -> Cond {
        let i = i.t[0].0;
        let mut ids = vec![];
        body.each(&mut |id| ids.push(id));
        if ids.iter().any(|id| self.newest[*id as usize] >= i) || body.size() > MAX_COND {
            return self.unknown();
        }
        All(Box::new(Each { i, lo, hi, body }))
    }
    /// Whether an unknown is made from `i`, or from any bound index when `i` is not given.
    fn uses(&self, id: Id, i: Option<Id>) -> bool {
        self.binds.get(&id).map_or(false, |b| i.map_or(true, |i| b.contains(&i)))
    }
    fn put_lin(&mut self, l: &Lin, i: Id, x: &Lin, done: &mut HashMap<Id, Lin>) -> Option<Lin> {
        let mut out = Lin::int(l.k);
        for (id, f) in &l.t {
            let v = if *id == i {
                x.clone()
            } else if let Some(v) = done.get(id) {
                v.clone()
            } else if self.uses(*id, Some(i)) {
                let (name, args) = self.made[id].clone();
                let r = self.ranges[*id as usize];
                let args = args.iter().map(|a| self.put_lin(a, i, x, done)).collect::<Option<Vec<_>>>()?;
                let v = match name {
                    "elem" => {
                        let kind = self.kinds.get(id).cloned().unwrap_or(Kind { range: r, fields: vec![] });
                        self.elem(&args[0], &args[1], &kind)
                    }
                    "field" => self.field(&args[0], args[1].k as usize, r),
                    "len" => self.len(&args[0], r.map_or(i64::MAX as i128, |r| r.1)),
                    "*" => self.times(&args[0], &args[1]),
                    "/" => self.divide(&args[0], &args[1]).0,
                    "%" => self.divide(&args[0], &args[1]).1,
                    ">>" => self.shift(&args[0], &args[1]),
                    "&" => self.mask(&args[0], &args[1]),
                    "min" => self.least(&args[0], &args[1]),
                    "max" => self.most(&args[0], &args[1]),
                    _ => self.term(name, args, r),
                };
                done.insert(*id, v.clone());
                v
            } else {
                Lin::var(*id)
            };
            out = self.mix(&out, 1, &v, *f)?;
        }
        Some(out)
    }
    /// `c` with `x` in place of `i`; something unknown where that is too large to follow.
    fn put(&mut self, c: &Cond, i: Id, x: &Lin) -> Cond {
        match c {
            Ge(l) => match self.put_lin(l, i, x, &mut HashMap::new()) {
                Some(l) => Ge(l),
                None => self.unknown(),
            },
            And(a) => And(a.iter().map(|c| self.put(c, i, x)).collect()),
            Or(a) => Or(a.iter().map(|c| self.put(c, i, x)).collect()),
            All(e) | One(e) => match (self.put_lin(&e.lo, i, x, &mut HashMap::new()), self.put_lin(&e.hi, i, x, &mut HashMap::new())) {
                (Some(lo), Some(hi)) => {
                    let e = Box::new(Each { i: e.i, lo, hi, body: self.put(&e.body, i, x) });
                    if matches!(c, All(_)) { All(e) } else { One(e) }
                }
                _ => self.unknown(),
            },
        }
    }

    // ------------------------------------------------------------ proofs

    pub fn prove(&mut self, goal: &Cond) -> bool {
        match goal {
            // One at a time is faster.
            And(all) => all.iter().all(|c| self.prove(c)),
            _ => self.prove_one(goal, MAX_SPLITS),
        }
    }
    /// A quick try, for choosing between two ways to describe a value. Not worth it inside a proof.
    fn plainly(&mut self, goal: &Cond) -> bool {
        !self.proving && self.prove_one(goal, 1)
    }
    /// Whether `goal` follows from what is known here: assume it is false, and look for a contradiction.
    fn prove_one(&mut self, goal: &Cond, splits: usize) -> bool {
        if self.exhausted() {
            return false;
        }
        let outer = std::mem::replace(&mut self.proving, true);
        let mut case = Case::default();
        self.add(&goal.not(), &mut case);
        // Only facts that share an unknown with the goal, directly or through other facts.
        let mut ids = case.ids();
        let mut used = vec![false; self.facts.len()];
        let mut count = 0;
        for _ in 0..4 {
            self.describe(&mut case);
            ids.extend(case.ids());
            // An `all` about an array matters when the goal has an element of it.
            let arrays: HashSet<Id> = case.places.iter().filter_map(|p| p.1 .0.id()).collect();
            let mut more = vec![];
            for (n, f) in self.facts.iter().enumerate().rev() {
                self.work += 1;
                if used[n] || count >= MAX_FACTS {
                    continue;
                }
                let (mut any, mut hit, all) = (false, false, f.has_all());
                f.each(&mut |id| {
                    any = true;
                    hit |= ids.contains(&id)
                        || all && self.array_of(id).map_or(false, |a| arrays.contains(&a));
                });
                if hit || !any {
                    used[n] = true;
                    count += 1;
                    more.push(f.clone());
                }
            }
            if more.is_empty() {
                break;
            }
            for f in more {
                f.each(&mut |id| {
                    ids.insert(id);
                });
                self.add(&f, &mut case);
            }
        }
        let r = self.refute(case, splits);
        self.proving = outer;
        r
    }

    /// Adds a statement that is true in this case.
    fn add(&mut self, c: &Cond, case: &mut Case) {
        match c {
            Ge(l) => case.rows.push(l.clone()),
            And(all) => all.iter().for_each(|c| self.add(c, case)),
            Or(all) if all.len() == 1 => self.add(&all[0], case),
            Or(all) => case.ors.push(all.clone()),
            All(e) => case.alls.push((**e).clone()),
            One(e) => {
                // Call it `x`.
                let x = self.fresh(INT);
                let (low, high) = (self.le(&e.lo, &x), self.lt(&x, &e.hi));
                let body = self.put(&e.body, e.i, &x);
                [low, high, body].iter().for_each(|c| self.add(c, case));
            }
        }
    }

    /// Adds what is always true of the unknowns in a case.
    fn describe(&mut self, case: &mut Case) {
        let mut new: Vec<Id> = case.ids().into_iter().filter(|id| !case.known.contains(id)).collect();
        new.sort_unstable();
        while let Some(id) = new.pop() {
            if !case.known.insert(id) {
                continue;
            }
            // A field of an element says something about the element.
            if let Some(("field", a)) = self.made.get(&id) {
                new.extend(a[0].id());
            }
            if self.uses(id, None) {
                continue;
            }
            for c in self.axioms.get(&id).cloned().unwrap_or_default() {
                self.add(&c, case);
            }
            let (a, i) = match self.place_of(id) {
                Some((a, i)) => (a.clone(), i.clone()),
                None => continue,
            };
            // Two elements of one array are the same number, or have different indexes.
            let kind = self.kinds.get(&id).cloned().unwrap_or(Kind { range: self.ranges[id as usize], fields: vec![] });
            for (other, (b, j)) in &case.places {
                if a == *b && case.pairs < MAX_SPLITS && (kind.range.is_some() || !kind.fields.is_empty()) {
                    case.pairs += 1;
                    let same = self.alike(&Lin::var(id), &Lin::var(*other), &kind);
                    case.last.push(vec![self.lt(&i, j), self.lt(j, &i), same]);
                }
            }
            case.places.push((id, (a, i)));
        }
    }

    /// Uses each `all` for the indexes that this case mentions. Says whether that added anything.
    fn apply(&mut self, case: &mut Case) -> bool {
        let mut added = false;
        for e in case.alls.clone() {
            let mut inside = vec![];
            e.body.each(&mut |id| inside.push(id));
            let mut at = vec![];
            for id in inside {
                let of = match self.made.get(&id) {
                    Some(("field", a)) => a[0].id().unwrap_or(id),
                    _ => id,
                };
                let (a, j) = match self.place_of(of) {
                    Some(p) => p,
                    None => continue,
                };
                // The element is `a[i + k]`: it speaks of `a[x]` when `i` is `x - k`.
                let k = match self.mix(j, 1, &Lin::var(e.i), -1).filter(|k| !k.t.iter().any(|t| t.0 == e.i)) {
                    Some(k) => k,
                    None => continue,
                };
                for (_, (b, x)) in &case.places {
                    if a == b {
                        at.extend(self.mix(x, 1, &k, -1));
                    }
                }
            }
            for x in at {
                if x.t.iter().any(|t| self.uses(t.0, None)) || case.uses.len() >= MAX_USES || case.uses.iter().any(|u| u.0 == e && u.1 == x) {
                    continue;
                }
                case.uses.push((e.clone(), x.clone()));
                let c = Or(vec![self.lt(&x, &e.lo), self.le(&e.hi, &x), self.put(&e.body, e.i, &x)]);
                self.add(&c, case);
                added = true;
            }
        }
        if added {
            self.describe(case);
        }
        added
    }

    /// Whether a case can never happen.
    fn refute(&mut self, mut case: Case, splits: usize) -> bool {
        loop {
            if self.exhausted() {
                return false;
            }
            if self.contradict(&case.rows) {
                return true;
            }
            // Drop choices that cannot be; take the ones with no other choice left.
            let mut found = false;
            for i in (0..case.ors.len()).rev() {
                let all = std::mem::take(&mut case.ors[i]);
                let mut left = vec![];
                for c in all {
                    let mut rows = vec![];
                    plain_rows(&c, &mut rows);
                    if rows.is_empty() || !self.clashes(rows, &case.rows) {
                        left.push(c);
                    }
                }
                if left.len() < 2 {
                    case.ors.remove(i);
                    match left.pop() {
                        Some(c) => self.add(&c, &mut case),
                        None => return true,
                    }
                    found = true;
                } else {
                    case.ors[i] = left;
                }
            }
            if found {
                self.describe(&mut case);
                continue;
            }
            if self.apply(&mut case) {
                continue;
            }
            if case.last.is_empty() {
                break;
            }
            case.ors.append(&mut case.last);
        }
        if splits == 0 || case.ors.is_empty() {
            return false;
        }
        // Paths that met say the most, so ask first which one was taken.
        let weight = |all: &[Cond]| all.iter().map(Cond::size).sum::<usize>();
        let n = (0..case.ors.len()).max_by_key(|n| weight(&case.ors[*n])).unwrap();
        case.ors.remove(n).iter().all(|c| {
            let mut case = case.clone();
            self.add(c, &mut case);
            self.describe(&mut case);
            self.refute(case, splits - 1)
        })
    }

    /// Whether new rows contradict rows that agree with each other. Only connected ones can matter.
    fn clashes(&mut self, mut new: Vec<Lin>, rows: &[Lin]) -> bool {
        let mut ids: HashSet<Id> = new.iter().flat_map(|l| l.t.iter().map(|t| t.0)).collect();
        let mut left: Vec<&Lin> = rows.iter().collect();
        loop {
            self.work += left.len();
            let before = left.len();
            left.retain(|l| {
                let hit = l.t.iter().any(|t| ids.contains(&t.0));
                if hit {
                    ids.extend(l.t.iter().map(|t| t.0));
                    new.push((*l).clone());
                }
                !hit
            });
            if left.len() == before {
                return self.contradict(&new);
            }
        }
    }

    /// Fourier-Motzkin elimination: removes one unknown at a time by adding up pairs of rows.
    fn contradict(&mut self, rows: &[Lin]) -> bool {
        // Factors to the smallest constant seen with them.
        let mut all: BTreeMap<Vec<(Id, i128)>, i128> = BTreeMap::new();
        let mut ids: Vec<Id> = rows.iter().flat_map(|l| l.t.iter().map(|t| t.0)).collect();
        ids.sort_unstable();
        ids.dedup();
        for l in rows {
            if add_row(&mut all, l.clone()) {
                return true;
            }
        }
        for id in ids {
            if let Some((lo, hi)) = self.ranges[id as usize] {
                if add_row(&mut all, Lin { t: vec![(id, 1)], k: -lo }) || add_row(&mut all, Lin { t: vec![(id, -1)], k: hi }) {
                    return true;
                }
            }
        }
        loop {
            self.work += all.len();
            let mut counts: BTreeMap<Id, (usize, usize)> = BTreeMap::new();
            for t in all.keys().flatten() {
                let c = counts.entry(t.0).or_default();
                if t.1 > 0 { c.0 += 1 } else { c.1 += 1 }
            }
            let id = match counts.iter().min_by_key(|(_, (p, n))| p * n) {
                Some((id, _)) => *id,
                None => return false,
            };
            let (mut up, mut down) = (vec![], vec![]);
            let mut left = BTreeMap::new();
            for (t, k) in all {
                match t.iter().find(|t| t.0 == id).map(|t| t.1) {
                    Some(f) if f > 0 => up.push((f, Lin { t, k })),
                    Some(f) => down.push((-f, Lin { t, k })),
                    None => {
                        left.insert(t, k);
                    }
                }
            }
            all = left;
            if all.len() + up.len() * down.len() > MAX_ROWS {
                return false;
            }
            for (f, a) in &up {
                for (g, b) in &down {
                    self.work += 1;
                    // A row that gets too large is dropped, which only loses a fact.
                    if let Some(l) = a.mix(*g, b, *f) {
                        if add_row(&mut all, l) {
                            return true;
                        }
                    }
                }
            }
        }
    }
}

/// Adds a row and says whether it can never be true. Dividing by the common factor may round down.
fn add_row(all: &mut BTreeMap<Vec<(Id, i128)>, i128>, mut l: Lin) -> bool {
    let mut g = 0i128;
    for (_, f) in &l.t {
        let (mut a, mut b) = (g, f.abs());
        while b != 0 {
            let r = a % b;
            a = b;
            b = r;
        }
        g = a;
    }
    if g == 0 {
        return l.k < 0;
    }
    l.t.iter_mut().for_each(|t| t.1 /= g);
    let k = l.k.div_euclid(g);
    let old = all.entry(l.t).or_insert(k);
    *old = k.min(*old);
    false
}

/// The parts of a statement that are rows on their own.
fn plain_rows(c: &Cond, rows: &mut Vec<Lin>) {
    match c {
        Ge(l) => rows.push(l.clone()),
        And(all) => all.iter().for_each(|c| plain_rows(c, rows)),
        _ => {}
    }
}

/// One way that things could be, while looking for a contradiction.
#[derive(Clone, Default)]
struct Case {
    rows: Vec<Lin>,
    ors: Vec<Vec<Cond>>,
    /// Tried only when nothing else is left.
    last: Vec<Vec<Cond>>,
    alls: Vec<Each>,
    known: HashSet<Id>,
    /// Array elements in this case, with their array and index.
    places: Vec<(Id, (Lin, Lin))>,
    pairs: usize,
    uses: Vec<(Each, Lin)>,
}
impl Case {
    fn ids(&self) -> HashSet<Id> {
        let mut ids: HashSet<Id> = self.rows.iter().flat_map(|l| l.t.iter().map(|t| t.0)).collect();
        for c in self.ors.iter().flatten() {
            c.each(&mut |id| {
                ids.insert(id);
            });
        }
        ids
    }
}

/// What one way of reaching a point knows: the value of each variable, and facts.
pub type State = (Vec<Lin>, Vec<Cond>);

#[cfg(test)]
mod tests {
    use super::*;

    /// Everything proved must hold for all small values; most simple truths must be proved.
    #[test]
    fn agrees_with_brute_force() {
        let mut seed = 7u64;
        let mut rnd = |n: u64| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) % n
        };
        let (mut truths, mut proved) = (0, 0);
        for _ in 0..4000 {
            let mut p = Prover::default();
            let v: Vec<Lin> = (0..3).map(|_| p.fresh(Some((-4, 4)))).collect();
            let two = Lin::int(rnd(3) as i128 + 1);
            let (q, r) = p.divide(&v[0], &two);
            let all = [v[0].clone(), v[1].clone(), v[2].clone(), q, r];
            // Each statement: x * a + y * b + k >= 0.
            let mut st = || (rnd(5), rnd(5), rnd(5) as i128 - 2, rnd(5) as i128 - 2, rnd(9) as i128 - 4);
            let raw: Vec<_> = (0..4).map(|_| st()).collect();
            let c: Vec<Cond> = raw.iter().map(|s| {
                let mut l = all[s.0 as usize].mix(s.2, &all[s.1 as usize], s.3).unwrap();
                l.k += s.4;
                Ge(l)
            }).collect();
            p.assume(c[0].clone());
            p.assume(Or(vec![c[1].clone(), c[2].clone()]));
            let yes = p.prove(&c[3]);
            let d = two.k;
            let mut truth = true;
            for n in 0..729 {
                let x = [n % 9 - 4, n / 9 % 9 - 4, n / 81 - 4];
                let x = [x[0], x[1], x[2], x[0] / d, x[0] % d];
                let ok = |s: &(u64, u64, i128, i128, i128)| x[s.0 as usize] * s.2 + x[s.1 as usize] * s.3 + s.4 >= 0;
                truth &= !(ok(&raw[0]) && (ok(&raw[1]) || ok(&raw[2]))) || ok(&raw[3]);
            }
            assert!(truth || !yes, "proved something false: {:?}", raw);
            truths += truth as u32;
            proved += yes as u32;
        }
        assert!(proved * 10 > truths * 9, "proved only {} of {}", proved, truths);
    }
}
