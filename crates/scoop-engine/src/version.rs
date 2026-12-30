use std::cmp::Ordering;
use time::OffsetDateTime;

/// Scoop compares release components, prerelease labels and post-release builds
/// rather than treating every version mismatch as a pending upgrade.
pub(crate) fn updatable(installed: &str, candidate: &str, force: bool, nightly: bool) -> bool {
    if installed.eq_ignore_ascii_case(candidate) {
        return false;
    }
    let installed = installed.to_ascii_lowercase().replace('+', "-");
    let candidate = candidate.to_ascii_lowercase().replace('+', "-");
    if installed.starts_with("nightly") && candidate.starts_with("nightly") {
        let date = OffsetDateTime::now_local()
            .unwrap_or_else(|_| OffsetDateTime::now_utc())
            .date();
        let today = format!(
            "{:04}{:02}{:02}",
            date.year(),
            u8::from(date.month()),
            date.day()
        );
        let i = installed.split('-').nth(1).unwrap_or(&today);
        let c = candidate.split('-').nth(1).unwrap_or(&today);
        return nightly && (i < c || force && i != c);
    }
    let order = compare(&candidate, &installed, '-');
    order.is_gt() || (force && order.is_ne())
}

fn parts(value: &str, separator: char) -> Vec<&str> {
    let mut result = Vec::new();
    for component in value.split(separator).filter(|s| !s.is_empty()) {
        let mut rest = component;
        while !rest.is_empty() {
            let letters = rest.as_bytes()[0].is_ascii_alphabetic();
            let size = rest
                .find(|ch: char| ch.is_ascii_alphabetic() != letters)
                .unwrap_or(rest.len());
            let (part, tail) = rest.split_at(size);
            result.push(part);
            rest = tail;
        }
    }
    result
}

fn compare(a: &str, b: &str, separator: char) -> Ordering {
    let aa = parts(a, separator);
    let bb = parts(b, separator);
    for (&x, &y) in aa.iter().zip(&bb) {
        let order = if x == y {
            Ordering::Equal
        } else if separator == '-' && (x.contains('.') || y.contains('.')) {
            compare(x, y, '.')
        } else if separator != '_' && (x.contains('_') || y.contains('_')) {
            compare(x, y, '_')
        } else if let (Ok(i), Ok(j)) = (x.parse::<u128>(), y.parse::<u128>()) {
            i.cmp(&j)
        } else {
            x.cmp(y)
        };
        if !order.is_eq() {
            return order;
        }
    }
    let suffix = |s: &str| {
        if ["pre", "rc", "alpha", "beta"].iter().any(|q| s.contains(q)) {
            Ordering::Less
        } else {
            Ordering::Greater
        }
    };
    if let Some(extra) = aa.get(bb.len()) {
        suffix(extra)
    } else if let Some(extra) = bb.get(aa.len()) {
        suffix(extra).reverse()
    } else {
        Ordering::Equal
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_release_numbers_and_held_back_buckets() {
        for (old, new) in [
            ("1.2.9", "1.2.10"),
            ("1.4-rc1", "1.4"),
            ("1.1", "1.1+4"),
            ("1.2beta2", "1.2beta11"),
            ("21_09", "21_10"),
            ("v1.1", "v1.11"),
        ] {
            assert!(updatable(old, new, false, false), "{old} -> {new}");
            assert!(!updatable(new, old, false, false));
            assert!(updatable(new, old, true, false));
        }
        assert!(!updatable("1.00", "1.0", false, false));
        assert!(!updatable("nightly-20000101", "nightly", false, false));
        assert!(updatable("nightly-20000101", "nightly", false, true));
    }
}
