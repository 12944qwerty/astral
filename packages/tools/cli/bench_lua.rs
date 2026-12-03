use crate::flags::Flags;
use crate::repo::{self, strings};

const WORKLOADS: [&str; 6] = ["calls", "strings", "tables", "patterns", "json", "plugin"];
const OPTIMIZATION: &str = "-O2";
const REPORT: &str = "docs/benchmarks/lua-runtimes.md";

fn milliseconds(program: &str, arguments: &[String]) -> Result<f64, String> {
    let text = repo::output(&repo::path(&[]), program, arguments)?;
    text.trim()
        .parse::<f64>()
        .map_err(|error| format!("{program} printed {text:?}: {error}"))
}

fn median(mut samples: Vec<f64>) -> f64 {
    samples.sort_by(f64::total_cmp);
    samples[samples.len() / 2]
}

fn sample(program: &str, arguments: &[String], runs: usize) -> Result<f64, String> {
    let mut samples = Vec::with_capacity(runs);
    for _ in 0..runs {
        samples.push(milliseconds(program, arguments)?);
    }
    Ok(median(samples))
}

fn version(program: &str, arguments: &[&str]) -> String {
    repo::output(&repo::path(&[]), program, &strings(arguments))
        .map(|text| text.lines().next().unwrap_or_default().trim().to_owned())
        .unwrap_or_default()
}

pub fn run(arguments: &[String]) -> Result<(), String> {
    let flags = Flags::new("bench-lua")
        .string("runs", "5")
        .boolean("write")
        .parse(arguments)?;
    let runs = flags
        .get("runs")
        .parse::<usize>()
        .map_err(|error| format!("--runs: {error}"))?
        .max(1);
    let pluto = crate::test::build_pluto(OPTIMIZATION)?;
    let mut rows = Vec::new();
    for workload in WORKLOADS {
        let script = repo::text(&repo::path(&[
            "packages",
            "tools",
            "support",
            "lua-bench",
            &format!("{workload}.lua"),
        ]));
        let pluto_ms = sample(&pluto, std::slice::from_ref(&script), runs)?;
        let luau_ms = sample("luau", &strings(&["-O2", &script]), runs)?;
        rows.push(format!(
            "| {workload} | {pluto_ms:.1} | {luau_ms:.1} | {:.2}x |",
            pluto_ms / luau_ms
        ));
    }
    let report = format!(
        "# Lua runtimes\n\nMedian of {runs} runs per workload, in milliseconds, from `astral bench-lua` on the build machine. {} is built with `{OPTIMIZATION}` as in the app; Luau runs with `luau -O2`. The ratio is Pluto time over Luau time, so below 1 means Pluto is faster.\n\n| workload | Pluto | Luau | ratio |\n| --- | --- | --- | --- |\n{}\n",
        version(&pluto, &["-v"])
            .split(',')
            .next()
            .unwrap_or("Pluto"),
        rows.join("\n")
    );
    print!("{report}");
    if flags.flag("write") {
        let path = repo::path(&[REPORT]);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        std::fs::write(&path, report).map_err(|error| format!("{REPORT}: {error}"))?;
    }
    Ok(())
}
