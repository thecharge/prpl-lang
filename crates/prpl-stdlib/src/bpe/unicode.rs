//! Canonical normalization with source byte ranges. See `scripts/generate_bpe_unicode.py`.
use std::ops::Range;
use std::sync::LazyLock;

fn rows<const N: usize>(source: &str) -> Vec<[u32; N]> {
    source
        .lines()
        .map(|line| {
            let mut cols = line.split(',');
            std::array::from_fn(|_| cols.next().unwrap().parse().unwrap())
        })
        .collect()
}

static CLASSES: LazyLock<Vec<[u32; 3]>> = LazyLock::new(|| rows(include_str!("data/classes.csv")));
static EXPANDED: LazyLock<Vec<[u32; 5]>> =
    LazyLock::new(|| rows(include_str!("data/expanded.csv")));
static PAIRS: LazyLock<Vec<[u32; 3]>> = LazyLock::new(|| rows(include_str!("data/pairs.csv")));

fn properties(cp: u32) -> [u32; 3] {
    CLASSES[CLASSES.partition_point(|r| r[0] <= cp) - 1]
}

fn decompose(cp: u32) -> [u32; 4] {
    if (0xac00..0xd7a4).contains(&cp) {
        let s = cp - 0xac00;
        let t = s % 28;
        return [
            0x1100 + s / 588,
            0x1161 + s % 588 / 28,
            if t == 0 { 0 } else { 0x11a7 + t },
            0,
        ];
    }
    if let Ok(i) = EXPANDED.binary_search_by_key(&cp, |r| r[0]) {
        let [_, a, b, c, d] = EXPANDED[i];
        return [a, b, c, d];
    }
    [cp, 0, 0, 0]
}

fn join(a: u32, b: u32) -> Option<u32> {
    if (0x1100..0x1113).contains(&a) && (0x1161..0x1176).contains(&b) {
        return Some(0xac00 + ((a - 0x1100) * 21 + b - 0x1161) * 28);
    }
    if (0xac00..0xd7a4).contains(&a)
        && (a - 0xac00).is_multiple_of(28)
        && (0x11a8..0x11c3).contains(&b)
    {
        return Some(a + b - 0x11a7);
    }
    let i = PAIRS.binary_search_by_key(&(a, b), |r| (r[0], r[1])).ok()?;
    Some(PAIRS[i][2])
}

struct Point {
    cp: u32,
    class: u32,
    range: Range<usize>,
}

fn ordered(input: &str) -> Vec<Point> {
    let mut pts: Vec<Point> = Vec::new();
    let mut start = 0;
    for (i, c) in input.char_indices() {
        for (index, cp) in decompose(c as u32).into_iter().enumerate() {
            if index > 0 && cp == 0 {
                break;
            }
            let class = properties(cp)[2];
            if class == 0 {
                pts[start..].sort_by_key(|x| x.class);
                start = pts.len() + 1;
            }
            pts.push(Point {
                cp,
                class,
                range: i..i + c.len_utf8(),
            });
        }
    }
    pts[start..].sort_by_key(|x| x.class);
    pts
}

pub(super) fn nfc(input: &str) -> (String, Vec<Range<usize>>) {
    let mut out: Vec<Point> = Vec::new();
    let mut starter = 0;
    let mut prev = 0;
    for p in ordered(input) {
        if (prev == 0 || prev < p.class)
            && let Some(base) = out.get_mut(starter)
            && let Some(cp) = join(base.cp, p.cp)
        {
            base.cp = cp;
            base.range.start = base.range.start.min(p.range.start);
            base.range.end = base.range.end.max(p.range.end);
            continue;
        }
        if p.class == 0 {
            starter = out.len();
        }
        prev = p.class;
        out.push(p);
    }
    let mut text = String::new();
    let mut ranges = Vec::new();
    for p in out {
        let c = char::from_u32(p.cp).unwrap();
        text.push(c);
        ranges.extend(std::iter::repeat_n(p.range, c.len_utf8()));
    }
    (text, ranges)
}

pub(super) fn align(input: &str, mut start: usize, mut end: usize) -> Range<usize> {
    while start > 0 && !input.is_char_boundary(start) {
        start -= 1;
    }
    while end < input.len() && !input.is_char_boundary(end) {
        end += 1;
    }
    start..end
}

pub(super) fn boundary(input: &str) -> usize {
    let mut iter = input.char_indices().peekable();
    let Some((_, first)) = iter.next() else {
        return 0;
    };
    let mut kind = properties(first as u32)[1];
    let mut last = 0;
    if first == ' '
        && let Some(&(i, c)) = iter.peek()
        && properties(c as u32)[1] != 4
    {
        kind = properties(c as u32)[1];
        last = i;
        iter.next();
    }
    for (i, c) in iter {
        if properties(c as u32)[1] != kind {
            return if kind == 4 && last > 0 { last } else { i };
        }
        last = i;
    }
    input.len()
}
