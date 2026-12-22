use crate::{
    commands::DoctorAction,
    output::{print_info, print_json, print_table},
};
use mihound::doctor::{
    explain_check, fix_doctor, list_checks, run_doctor, DoctorRunOptions, DoctorStatus,
};

pub async fn handle_doctor(
    action: DoctorAction,
    target: &crate::target::ControllerOptions,
    json: bool,
) -> anyhow::Result<u8> {
    match action {
        DoctorAction::Run { only } => {
            let options = DoctorRunOptions { only };
            let report = if target.controller.is_some() {
                mihound::doctor::run_controller_doctor(&target.resolve().await?.client, options)
                    .await?
            } else {
                run_doctor(&mihound::MihomoHome::from_env()?, options).await?
            };
            if json {
                print_json(&report)?;
            } else {
                print_doctor_report(&report)?;
            }

            return Ok(if report.has_failures() { 1 } else { 0 });
        }
        DoctorAction::List => {
            if json {
                print_json(&list_checks())?;
                return Ok(0);
            }
            for check in list_checks() {
                let fix = if check.fixable {
                    " (fix available)"
                } else {
                    ""
                };
                print_info(format_args!("{}{}\n  {}", check.id, fix, check.summary))?;
            }
            print_info("Use `doctor explain <ID>` for details or `doctor run --only <ID>` to check one item.")?;
        }
        DoctorAction::Fix { only } => {
            let report =
                fix_doctor(&mihound::MihomoHome::from_env()?, DoctorRunOptions { only }).await?;
            if json {
                print_json(&report)?;
            } else if report.fixes.is_empty() {
                print_info("No safe doctor fixes matched the filter")?;
            } else {
                let rows = report
                    .fixes
                    .iter()
                    .map(|fix| vec![fix.id.clone(), fix.summary.clone()])
                    .collect();
                print_table(&["Check", "Applied Fix"], rows)?;
            }
        }
        DoctorAction::Explain { check_id } => {
            let info = explain_check(&check_id)?;
            if json {
                print_json(&info)?;
                return Ok(0);
            }
            print_info(info.summary)?;
            print_info(format_args!("id: {}", info.id))?;
            print_info(format_args!("category: {}", info.category))?;
            print_info(format_args!(
                "fixable: {}",
                if info.fixable { "yes" } else { "no" }
            ))?;
            print_info(format_args!(
                "default: {}",
                if info.default_enabled { "yes" } else { "no" }
            ))?;
            print_info(format_args!("why: {}", info.why))?;
            print_info(format_args!("fail means: {}", info.fail_means))?;
            print_hint(info.id, info.hint)?;
        }
    }

    Ok(0)
}

fn print_doctor_report(report: &mihound::doctor::DoctorReport) -> std::io::Result<()> {
    if report.checks.is_empty() {
        return print_info("No doctor checks matched the filter");
    }
    for check in &report.checks {
        print_info(format_args!(
            "[{}] {}  {}",
            check.status.as_str(),
            check.id,
            check.summary
        ))?;
        if let Some(hint) = &check.hint {
            print_hint(&check.id, hint)?;
        }
    }
    print_info(format_args!(
        "doctor: {} pass, {} warn, {} fail, {} skip",
        report.count_by_status(DoctorStatus::Pass),
        report.count_by_status(DoctorStatus::Warn),
        report.count_by_status(DoctorStatus::Fail),
        report.count_by_status(DoctorStatus::Skip),
    ))
}

fn print_hint(id: &str, hint: &str) -> std::io::Result<()> {
    let command = match id {
        "config.configs_dir" => " Use `config path` and `doctor fix --only config`.",
        "config.current_yaml" => " See `config list` and `config use <PROFILE>`.",
        "version.binary_available" => " Use `version update` or `version use <VERSION>`.",
        "service.stale_pid" => " Use `doctor fix --only service.stale_pid`.",
        _ => "",
    };
    print_info(format_args!("       {hint}{command}"))
}
