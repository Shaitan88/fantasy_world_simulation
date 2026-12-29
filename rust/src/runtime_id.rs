//! Runtime-only instance leases: preserve checked, relaxed fetch-update semantics
//! on the declared Rust 1.70 MSRV without using the deprecated API.
use std::sync::atomic::{AtomicU64, Ordering};

pub(crate) fn next(counter: &AtomicU64) -> Result<u64, ()> {
    let mut current = counter.load(Ordering::Relaxed);
    loop {
        let successor = current.checked_add(1).ok_or(())?;
        match counter.compare_exchange_weak(
            current,
            successor,
            Ordering::Relaxed,
            Ordering::Relaxed,
        ) {
            Ok(previous) => return Ok(previous),
            Err(observed) => current = observed,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exclusive_end_never_wraps() {
        let counter = AtomicU64::new(u64::MAX - 1);
        assert_eq!(next(&counter), Ok(u64::MAX - 1));
        assert_eq!(next(&counter), Err(()));
        assert_eq!(counter.load(Ordering::Relaxed), u64::MAX);
    }
    #[test]
    fn concurrent_allocations_are_unique() {
        let counter = AtomicU64::new(1);
        let mut ids = std::thread::scope(|scope| {
            let jobs: Vec<_> = (0..8)
                .map(|_| {
                    let c = &counter;
                    scope.spawn(move || (0..100).map(|_| next(c).unwrap()).collect::<Vec<_>>())
                })
                .collect();
            jobs.into_iter()
                .flat_map(|j| j.join().unwrap())
                .collect::<Vec<_>>()
        });
        ids.sort_unstable();
        assert_eq!(ids, (1..=800).collect::<Vec<_>>());
        assert_eq!(counter.load(Ordering::Relaxed), 801);
    }
}
