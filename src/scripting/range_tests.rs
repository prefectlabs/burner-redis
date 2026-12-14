use super::RedisValue;
use crate::store::Store;
use bytes::Bytes;
use hegel::{TestCase, generators as gs};

#[hegel::test]
fn lua_score_range_matches_sorted_list(tc: TestCase) {
    let store = Store::new();
    let mut entries = Vec::new();
    for i in 0..tc.draw(gs::integers::<u8>().max_value(32)) {
        let score = tc.draw(gs::integers::<i8>().min_value(-4).max_value(4));
        let member = Bytes::from(vec![255 - i, 0]);
        entries.push((score, member));
    }
    if !entries.is_empty() {
        let members = entries
            .iter()
            .map(|(s, m)| (*s as f64, m.clone()))
            .collect();
        store
            .zadd("q".into(), members, false, false, false, false, false)
            .unwrap();
    }
    entries.sort();
    let lo = tc.draw(gs::integers::<i8>().min_value(-5).max_value(5));
    let hi = tc.draw(gs::integers::<i8>().min_value(-5).max_value(5));
    let open_lo = tc.draw(gs::booleans());
    let open_hi = tc.draw(gs::booleans());
    let bound = |n: i8, open: bool| format!("{}{n}", if open { "(" } else { "" });
    let mut args = vec![bound(lo, open_lo).into(), bound(hi, open_hi).into()];
    let scores = tc.draw(gs::booleans());
    if scores {
        args.push("WITHSCORES".into());
    }
    entries.retain(|(s, _)| {
        (*s > lo || (!open_lo && *s == lo)) && (*s < hi || (!open_hi && *s == hi))
    });
    if tc.draw(gs::booleans()) {
        let offset = tc.draw(gs::integers::<usize>().max_value(12));
        let count = tc.draw(gs::integers::<i32>().min_value(-2).max_value(12));
        args.extend([
            "LIMIT".into(),
            offset.to_string().into(),
            count.to_string().into(),
        ]);
        entries.drain(..offset.min(entries.len()));
        if count >= 0 {
            entries.truncate(count as usize);
        }
    }
    let mut expected = Vec::new();
    for (score, member) in entries {
        expected.push(member);
        if scores {
            expected.push(score.to_string().into());
        }
    }
    let reply = store
        .eval(
            "return redis.call('ZRANGEBYSCORE', 'q', unpack(ARGV))",
            vec![],
            args,
        )
        .unwrap();
    let RedisValue::Array(items) = reply else {
        panic!("{reply:?}")
    };
    let actual: Vec<_> = items
        .into_iter()
        .map(|item| match item {
            RedisValue::BulkString(bytes) => bytes,
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(actual, expected);
}

#[test]
fn open_lower_bound_keeps_the_immediate_successor() {
    use std::ops::Bound::{Excluded, Included};

    use crate::store::SortedSet;

    let mut set = SortedSet::new();
    let scores = [
        f64::NEG_INFINITY,
        f64::MIN,
        -f64::from_bits(1),
        -0.0,
        0.0,
        f64::from_bits(1),
        1.0,
        1.0_f64.next_up(),
        f64::MAX,
        f64::INFINITY,
    ];
    for (i, score) in scores.into_iter().enumerate() {
        set.insert(Bytes::from(vec![i as u8]), score);
    }
    for lo in scores {
        let actual: Vec<_> = set
            .range(Excluded(lo), Included(f64::INFINITY))
            .map(|(_, member)| member[0])
            .collect();
        let expected: Vec<_> = scores
            .iter()
            .enumerate()
            .filter(|(_, score)| **score > lo)
            .map(|(i, _)| i as u8)
            .collect();
        assert_eq!(actual, expected, "lower bound {lo:?}");
    }
}
