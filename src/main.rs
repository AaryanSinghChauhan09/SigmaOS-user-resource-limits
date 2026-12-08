#![forbid(unsafe_code)]
use std::env;

fn main() {
    let args: Vec<String> = env::args().collect();
    match args.get(1).map(|s| s.as_str()) {
        Some("pid") if args.len() > 2 => {
            if let Ok(pid) = args[2].parse::<u32>() {
                for l in user_resource_limits::live(Some(pid)) {
                    println!(
                        "{:<28} {:>12} {:>12} {}",
                        l.name,
                        fmt(l.soft),
                        fmt(l.hard),
                        l.units
                    );
                }
            }
        }
        Some("plan") if args.len() > 4 => {
            // plan <pid> <limit-name> <soft> <hard>  ("unlimited" or number)
            let pid: u32 = args[2].parse().unwrap_or(0);
            let pv = |s: &str| {
                if s == "unlimited" {
                    user_resource_limits::LimitValue::Inf
                } else {
                    s.parse::<u64>()
                        .map(user_resource_limits::LimitValue::Bytes)
                        .unwrap_or(user_resource_limits::LimitValue::Inf)
                }
            };
            match user_resource_limits::prlimit_plan(pid, &args[3], pv(&args[4]), pv(&args[5])) {
                Ok(cmd) => println!("{}", cmd.join(" ")),
                Err(e) => {
                    eprintln!("error: {e}");
                    std::process::exit(1);
                }
            }
        }
        _ => {
            let limits = user_resource_limits::live(None);
            for l in &limits {
                println!(
                    "{:<28} {:>12} {:>12} {}",
                    l.name,
                    fmt(l.soft),
                    fmt(l.hard),
                    l.units
                );
            }
            let findings = user_resource_limits::audit(&limits);
            for f in findings {
                println!("finding: {f}");
            }
        }
    }
}

fn fmt(v: user_resource_limits::LimitValue) -> String {
    match v {
        user_resource_limits::LimitValue::Inf => "unlimited".into(),
        user_resource_limits::LimitValue::Bytes(n) => n.to_string(),
    }
}
