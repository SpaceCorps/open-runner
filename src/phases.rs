//! Measured, completed intervals only. Unknown and old jobs have no entries.
use std::collections::{BTreeMap, HashMap};

pub type PhaseTimes = BTreeMap<String, u64>;
pub fn parse(text: &str) -> HashMap<String, PhaseTimes> {
    let mut jobs = HashMap::<String, PhaseTimes>::new();
    for line in text.lines() {
        let fields: Vec<_> = line.split('\t').collect();
        let ["phase", id, key, seconds] = fields.as_slice() else {
            continue;
        };
        if !matches!(
            *key,
            "source_receive_s"
                | "admission_s"
                | "coordinator_setup_s"
                | "dispatch_s"
                | "setup_s"
                | "attached_s"
                | "container_s"
                | "artifact_copy_s"
                | "teardown_s"
                | "coordinator_return_s"
        ) {
            continue;
        }
        if let Ok(value) = seconds.parse::<u64>() {
            jobs.entry((*id).into()).or_default().insert((*key).into(), value);
        }
    }
    jobs
}

#[cfg(test)]
mod tests {
    #[test]
    fn accepts_only_completed_known_receipts() {
        let phases = super::parse(
            "old record\tignored\nphase\ta\tsource_receive_s\t3\nphase\ta\tsetup_s\t0\nphase\ta\tattached_s\t12\nphase\ta\tcontainer_s\t-1\nphase\ta\tunknown_s\t14\nphase\tb\tteardown_s\t8",
        );
        assert_eq!(phases["a"].len(), 3);
        assert_eq!(phases["a"]["source_receive_s"], 3);
        assert_eq!(phases["a"]["setup_s"], 0);
        assert_eq!(phases["a"]["attached_s"], 12);
        assert_eq!(phases["b"]["teardown_s"], 8);
        assert!(!phases.contains_key("old record"));
    }
}
