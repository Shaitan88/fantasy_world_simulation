//! Opt-in runtime diagnostics. Not simulation data, never serialized or hashed.
//! Fixed memory: 64 logarithmic ns buckets per phase, no retained per-event samples.
//! Parent and child phase times may overlap; worker times are sums, not wall time.
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(usize)]
pub enum Phase {
    PlanWaves,
    ValidateScopes,
    Projection,
    Dispatch,
    WaitReplies,
    QueueDelay,
    HandlerWork,
    MergeReplies,
    CommitWave,
    PrepareTransaction,
    PrepareAgenda,
    PrepareWorld,
    PrepareEconomy,
    CommitTransaction,
    Audit,
    PlanIntent,
    Encode,
    Decode,
}

pub const PHASES: [Phase; 18] = [
    Phase::PlanWaves,
    Phase::ValidateScopes,
    Phase::Projection,
    Phase::Dispatch,
    Phase::WaitReplies,
    Phase::QueueDelay,
    Phase::HandlerWork,
    Phase::MergeReplies,
    Phase::CommitWave,
    Phase::PrepareTransaction,
    Phase::PrepareAgenda,
    Phase::PrepareWorld,
    Phase::PrepareEconomy,
    Phase::CommitTransaction,
    Phase::Audit,
    Phase::PlanIntent,
    Phase::Encode,
    Phase::Decode,
];

#[derive(Clone, Debug)]
pub struct Stats {
    pub count: u64,
    pub total_ns: u128,
    pub min_ns: u64,
    pub max_ns: u64,
    buckets: [u64; 64],
}
impl Default for Stats {
    fn default() -> Self {
        Self {
            count: 0,
            total_ns: 0,
            min_ns: 0,
            max_ns: 0,
            buckets: [0; 64],
        }
    }
}
impl Stats {
    pub fn record(&mut self, elapsed: Duration) {
        let ns = elapsed.as_nanos().min(u64::MAX as u128) as u64;
        if self.count == 0 {
            self.min_ns = ns;
        } else {
            self.min_ns = self.min_ns.min(ns);
        }
        self.count = self.count.saturating_add(1);
        self.total_ns = self.total_ns.saturating_add(ns as u128);
        self.max_ns = self.max_ns.max(ns);
        // Bucket 0 includes zero and one ns; remaining buckets [2^i,2^(i+1)-1].
        let bucket = (63 - ns.max(1).leading_zeros()) as usize;
        self.buckets[bucket] = self.buckets[bucket].saturating_add(1);
    }
    /// Percentile upper bound (not exact percentile). 1..=100 inclusive.
    /// Clipped to the observed maximum; None if no samples or invalid percentile.
    pub fn percentile_upper_ns(&self, percent: u8) -> Option<u64> {
        if self.count == 0 || !(1..=100).contains(&percent) {
            return None;
        }
        let rank = (self.count as u128 * percent as u128 + 99) / 100;
        let mut seen = 0u128;
        for (i, n) in self.buckets.iter().enumerate() {
            seen += *n as u128;
            if seen >= rank {
                let bound = if i == 63 {
                    u64::MAX
                } else {
                    (1u64 << (i + 1)) - 1
                };
                return Some(bound.min(self.max_ns));
            }
        }
        Some(self.max_ns)
    }
}

#[derive(Clone, Debug)]
pub struct Profiler {
    stats: [Stats; PHASES.len()],
    pub projected_rows: u64,
    pub jobs: u64,
    pub proposed_mutations: u64,
    pub committed_changes: u64,
    pub accepted_transactions: u64,
    pub rejected_transactions: u64,
}
impl Default for Profiler {
    fn default() -> Self {
        Self {
            stats: std::array::from_fn(|_| Stats::default()),
            projected_rows: 0,
            jobs: 0,
            proposed_mutations: 0,
            committed_changes: 0,
            accepted_transactions: 0,
            rejected_transactions: 0,
        }
    }
}
impl Profiler {
    pub fn stats(&self, phase: Phase) -> &Stats {
        &self.stats[phase as usize]
    }
    pub fn record(&mut self, phase: Phase, elapsed: Duration) {
        self.stats[phase as usize].record(elapsed);
    }
    /// Explicit human/machine-readable diagnostic output; not called by engine.
    pub fn print(&self) {
        for phase in PHASES {
            let s = self.stats(phase);
            if s.count == 0 {
                continue;
            }
            println!("PROFILE phase={phase:?} count={} total_ns={} min_ns={} max_ns={} p50_upper_ns={} p95_upper_ns={} p99_upper_ns={}",
                     s.count, s.total_ns, s.min_ns, s.max_ns,
                     s.percentile_upper_ns(50).unwrap(), s.percentile_upper_ns(95).unwrap(),
                     s.percentile_upper_ns(99).unwrap());
        }
        println!("PROFILE_COUNTERS projected_rows={} jobs={} proposed_mutations={} committed_changes={} accepted_transactions={} rejected_transactions={}",
                 self.projected_rows, self.jobs, self.proposed_mutations, self.committed_changes,
                 self.accepted_transactions, self.rejected_transactions);
    }
}

/// No wall clock reads on the disabled path. A returned Err is still measured.
pub(crate) fn measure<T>(
    profiler: &mut Option<&mut Profiler>,
    phase: Phase,
    f: impl FnOnce() -> T,
) -> T {
    match profiler.as_deref_mut() {
        Some(p) => {
            let start = Instant::now();
            let result = f();
            p.record(phase, start.elapsed());
            result
        }
        None => f(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_histogram_reports_upper_bound() {
        let mut s = Stats::default();
        assert_eq!(s.percentile_upper_ns(95), None);
        for n in [0, 1, 2, 4, 9] {
            s.record(Duration::from_nanos(n));
        }
        assert_eq!((s.count, s.total_ns, s.min_ns, s.max_ns), (5, 16, 0, 9));
        assert_eq!(s.percentile_upper_ns(50), Some(3));
        assert_eq!(s.percentile_upper_ns(95), Some(9));
        assert_eq!(s.percentile_upper_ns(0), None);
        s.record(Duration::from_secs(u64::MAX));
        assert_eq!(s.max_ns, u64::MAX);
        assert_eq!(s.percentile_upper_ns(100), Some(u64::MAX));
    }
}
