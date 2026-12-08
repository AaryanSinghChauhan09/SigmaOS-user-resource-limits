#![forbid(unsafe_code)]
//! SigmaOS-user-resource-limits — rlimit inspection & plans.
//!
//! Parses /proc/self/limits (and per-process via /proc/PID/limits),
//! maps RLIMIT_* names to prlimit(1) args, and builds adjustment
//! plans with soft<=hard validation.

/// One limit row.
#[derive(Debug, Clone, PartialEq)]
pub struct Limit {
    pub name: String, // "Max cpu time"
    pub soft: LimitValue,
    pub hard: LimitValue,
    pub units: String,
}

/// Limit value: finite or infinity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LimitValue {
    Inf,
    Bytes(u64), // or generic unit per row
}

/// Parse "unlimited" or number.
pub fn parse_value(s: &str) -> LimitValue {
    let t = s.trim();
    if t == "unlimited" {
        return LimitValue::Inf;
    }
    t.parse::<u64>()
        .map(LimitValue::Bytes)
        .unwrap_or(LimitValue::Inf)
}

/// Parse /proc/PID/limits text.
pub fn parse_limits(text: &str) -> Vec<Limit> {
    let mut out = Vec::new();
    for line in text.lines().skip(1) {
        // header line
        let t = line.trim();
        if t.is_empty() {
            continue;
        }
        // columns: Limit | Soft Limit | Hard Limit | Units  (whitespace-aligned)
        // names contain spaces — split from right: last 3 fields are soft/hard/units
        let fields: Vec<&str> = t.split_whitespace().collect();
        if fields.len() < 4 {
            continue;
        }
        let units = fields.last().unwrap().to_string();
        let hard = parse_value(fields[fields.len() - 2]);
        let soft = parse_value(fields[fields.len() - 3]);
        let name = fields[..fields.len() - 3].join(" ");
        out.push(Limit {
            name,
            soft,
            hard,
            units,
        });
    }
    out
}

/// Read live limits for a pid (default self).
pub fn live(pid: Option<u32>) -> Vec<Limit> {
    let path = match pid {
        Some(p) => format!("/proc/{p}/limits"),
        None => "/proc/self/limits".into(),
    };
    std::fs::read_to_string(path)
        .map(|t| parse_limits(&t))
        .unwrap_or_default()
}

/// Map display name → RLIMIT constant name (prlimit arg).
pub fn rlimit_name(display: &str) -> Option<&'static str> {
    Some(match display {
        "Max cpu time" => "RLIMIT_CPU",
        "Max file size" => "RLIMIT_FSIZE",
        "Max data size" => "RLIMIT_DATA",
        "Max stack size" => "RLIMIT_STACK",
        "Max core file size" => "RLIMIT_CORE",
        "Max resident set" => "RLIMIT_RSS",
        "Max processes" => "RLIMIT_NPROC",
        "Max open files" => "RLIMIT_NOFILE",
        "Max locked memory" => "RLIMIT_MEMLOCK",
        "Max address space" => "RLIMIT_AS",
        "Max file locks" => "RLIMIT_LOCKS",
        "Max pending signals" => "RLIMIT_SIGPENDING",
        "Max msgqueue size" => "RLIMIT_MSGQUEUE",
        "Max nice priority" => "RLIMIT_NICE",
        "Max realtime priority" => "RLIMIT_RTPRIO",
        "Max realtime timeout" => "RLIMIT_RTTIME",
        _ => return None,
    })
}

/// Find a limit by name substring.
pub fn find<'a>(limits: &'a [Limit], name: &str) -> Option<&'a Limit> {
    limits.iter().find(|l| l.name.eq_ignore_ascii_case(name))
}

/// Build a prlimit command plan.
/// `prlimit --pid <pid> --<rlimit>=<soft>:<hard>` (or =inf).
pub fn prlimit_plan(
    pid: u32,
    display_name: &str,
    soft: LimitValue,
    hard: LimitValue,
) -> Result<Vec<String>, String> {
    let rl = rlimit_name(display_name).ok_or_else(|| format!("unknown limit '{display_name}'"))?;
    if let (LimitValue::Bytes(s), LimitValue::Bytes(h)) = (soft, hard) {
        if s > h {
            return Err("soft limit exceeds hard limit".into());
        }
    }
    let fmt = |v: LimitValue| match v {
        LimitValue::Inf => "unlimited".to_string(),
        LimitValue::Bytes(n) => n.to_string(),
    };
    Ok(vec![
        "prlimit".into(),
        format!("--pid={pid}"),
        format!("--{rl}={}:{}", fmt(soft), fmt(hard)),
    ])
}

/// Audit: limits that are unusually restrictive.
pub fn audit(limits: &[Limit]) -> Vec<String> {
    let mut out = Vec::new();
    for l in limits {
        if let LimitValue::Bytes(h) = l.hard {
            match l.name.as_str() {
                "Max open files" if h < 1024 => out.push(format!("{} hard={} is low", l.name, h)),
                "Max processes" if h < 256 => {
                    out.push(format!("{} hard={} may starve shells", l.name, h))
                }
                "Max stack size" if h > 0 && h < 1024 * 1024 => {
                    out.push(format!("{} hard={}KiB very small", l.name, h / 1024))
                }
                "Max core file size" if h == 0 => {} // common, not a finding
                _ => {}
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_fixture() {
        let t = "Limit                     Soft Limit           Hard Limit           Units     \n\
                 Max cpu time              unlimited            unlimited            seconds   \n\
                 Max open files            1048576              1048576              files     \n";
        let v = parse_limits(t);
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].soft, LimitValue::Inf);
        assert_eq!(v[1].hard, LimitValue::Bytes(1048576));
        assert_eq!(v[1].name, "Max open files");
    }

    #[test]
    fn rlimit_names() {
        assert_eq!(rlimit_name("Max open files"), Some("RLIMIT_NOFILE"));
        assert_eq!(rlimit_name("Max cpu time"), Some("RLIMIT_CPU"));
        assert!(rlimit_name("bogus").is_none());
    }

    #[test]
    fn plan_builds() {
        let p = prlimit_plan(
            1234,
            "Max open files",
            LimitValue::Bytes(65536),
            LimitValue::Bytes(1048576),
        )
        .unwrap();
        assert_eq!(p[0], "prlimit");
        assert!(p[2].contains("RLIMIT_NOFILE=65536:1048576"));
    }

    #[test]
    fn plan_rejects_soft_gt_hard() {
        assert!(prlimit_plan(
            1,
            "Max open files",
            LimitValue::Bytes(999),
            LimitValue::Bytes(1)
        )
        .is_err());
    }
}
