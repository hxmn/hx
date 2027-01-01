//! `hx copy` and `hx move`: like `cp` and `mv`, with directories and names
//! built from the date of a file (ADR-0018).

mod render;
mod report;

use std::path::PathBuf;
use std::process::ExitCode;
use std::time::SystemTime;

use hx_transfer::{
    Action, Carried, Plan, PlanOptions, Progress, Warning, carry_out, plan_transfer,
};

use crate::cli::TransferArgs;
use crate::ui::output::{Output, exit_code, print_json};
use crate::ui::text::RenderContext;
use report::{Report, Summary};

#[cfg(test)]
pub use report::DOCUMENTED_NAMES as REPORT_NAMES;

pub fn run(args: &TransferArgs, action: Action) -> anyhow::Result<ExitCode> {
    let output = Output::new(args.json);
    let options = PlanOptions {
        action,
        sources: &args.sources,
        destination: &args.destination,
        dir_format: args.format_dir.as_ref(),
        name_format: args.format_filename.as_ref(),
        hidden: args.hidden,
    };
    let current_dir = std::env::current_dir().ok();
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let cx = RenderContext {
        now: SystemTime::now(),
        current_dir: current_dir.as_deref(),
        home: home.as_deref(),
    };
    let plan = make_plan(&options, output)?;
    let carried = if args.dry_run {
        Carried::default()
    } else {
        carry_plan(&plan, action, output, &cx)
    };

    let warnings: Vec<Warning> = plan
        .warnings
        .iter()
        .chain(&carried.warnings)
        .cloned()
        .collect();
    let summary = Summary::new(&plan, &carried.outcomes);
    let code = exit_code(summary.failed + warnings.len());
    if args.json {
        print_json(&Report::new(
            action,
            args.dry_run,
            &plan,
            &carried.outcomes,
            &warnings,
            summary,
        ))?;
        return Ok(code);
    }
    if args.dry_run {
        for line in render::table(action, &plan.items, &cx) {
            println!("{line}");
        }
    }
    println!("{}", render::summary_line(action, args.dry_run, &summary));
    if args.dry_run {
        println!("Dry run: nothing changed.");
    }
    for line in render::notes(&summary, &warnings, &cx) {
        eprintln!("{line}");
    }
    for line in render::error_lines(action, &plan.items, &carried.outcomes, &cx) {
        eprintln!("{line}");
    }
    Ok(code)
}

fn make_plan(options: &PlanOptions, output: Output) -> anyhow::Result<Plan> {
    let progress = output.start_spinner("Scanning…".to_string());
    let plan = plan_transfer(options, &|step| {
        progress.set_message(match step {
            Progress::Dating { done, total } => format!("Reading dates {done}/{total}…"),
            Progress::Placing { done, total } => format!("Comparing {done}/{total}…"),
        });
    });
    progress.finish_and_clear();
    Ok(plan?)
}

fn carry_plan(plan: &Plan, action: Action, output: Output, cx: &RenderContext) -> Carried {
    let progress = output.start_spinner(String::new());
    let carried = carry_out(plan, action, &|index| {
        if let Some(item) = plan.items.get(index) {
            progress.set_message(format!(
                "{} {}/{}: {}",
                render::doing(action),
                index + 1,
                plan.items.len(),
                cx.path(&item.source)
            ));
        }
    });
    progress.finish_and_clear();
    carried
}
