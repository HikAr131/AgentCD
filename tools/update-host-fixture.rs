// A windowless AgentCD host for tools/test-update.mjs: the real updater library (debug build) in a
// process that can be renamed, killed and replaced. Built with `--cfg fixture_ready` or
// `--cfg fixture_crash`; the crash build dies as soon as it is started as the new version.
use agentcd_lib::app::updater::{startup, InstanceClaim, Manifest, PreparedUpdate, UpdateService};
use std::{fs, path::PathBuf, time::Duration};

fn main() {
    if let Err(error) = run() {
        eprintln!("{error}");
        std::process::exit(1);
    }
}

fn manifest(path: &str) -> Result<Manifest, String> {
    serde_json::from_slice(&fs::read(path).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
}

fn run() -> Result<(), String> {
    let args: Vec<_> = std::env::args().collect();
    if cfg!(fixture_crash)
        && args
            .iter()
            .any(|a| a == "--after-update" || a == "--fixture-plain-start")
    {
        std::process::exit(23);
    }
    if args.iter().any(|a| a == "--fixture-probe-production") {
        // Self-heal needs the single-instance mutex; a running AgentCD would make the run fail.
        return InstanceClaim::production()
            .map(drop)
            .map_err(|e| format!("{e:?}"));
    }
    let startup = startup().map_err(|e| format!("{e:?}"))?;
    let actual = std::env::current_exe().map_err(|e| e.to_string())?;
    let root = actual.parent().ok_or("no parent directory")?;
    let scope = std::env::var("AGENTCD_FIXTURE_SCOPE").map_err(|e| e.to_string())?;
    // Stands in for the single-instance lock that the handoff's teardown must release.
    let instance = InstanceClaim::acquire(&scope).map_err(|e| format!("{e:?}"))?;
    if startup.rolled_back {
        fs::write(root.join("rolled-back.txt"), b"rolled back").map_err(|e| e.to_string())?;
    }
    if args.iter().any(|arg| arg == "--fixture-hold-production") {
        let _production = InstanceClaim::production().map_err(|e| format!("{e:?}"))?;
        fs::write(root.join("production-held.txt"), b"locked").map_err(|e| e.to_string())?;
        std::thread::sleep(Duration::from_secs(30));
        return Ok(());
    }
    if let Some(at) = args
        .iter()
        .position(|arg| arg == "--fixture-interrupt-after-swap")
    {
        let prepared =
            PreparedUpdate::prepare(actual.clone(), PathBuf::from(&args[at + 1]), &manifest(&args[at + 2])?)
                .map_err(|e| format!("{e:?}"))?;
        fs::write(
            root.join("swapped-before-handoff.txt"),
            b"both renames finished",
        )
        .map_err(|e| e.to_string())?;
        std::mem::forget(prepared);
        std::thread::sleep(Duration::from_secs(30));
        return Ok(());
    }
    if args.iter().any(|arg| arg == "--fixture-service-install") {
        // Channel::from_process reads --update-manifest-url (debug builds only).
        let service = UpdateService::new(root.into(), "0.0.1").map_err(|e| format!("{e:?}"))?;
        let checked = service.check(true, |_| {}).map_err(|e| format!("{e:?}"))?;
        let version = checked.version.ok_or("no available fixture update")?;
        let prepared = service
            .prepare_install_fixture(&version)
            .map_err(|e| format!("{e:?}"))?;
        let outcome = prepared
            .handoff(|| {
                drop(instance);
                Ok(())
            })
            .map_err(|e| format!("{e:?}"))?;
        fs::write(root.join("outcome.txt"), format!("{outcome:?}")).map_err(|e| e.to_string())?;
        return Ok(());
    }
    if let Some(at) = args.iter().position(|a| a == "--fixture-install") {
        let prepared =
            PreparedUpdate::prepare(actual.clone(), PathBuf::from(&args[at + 1]), &manifest(&args[at + 2])?)
                .map_err(|e| format!("{e:?}"))?;
        let outcome = prepared
            .handoff(|| {
                drop(instance);
                Ok(())
            })
            .map_err(|e| format!("{e:?}"))?;
        fs::write(root.join("outcome.txt"), format!("{outcome:?}")).map_err(|e| e.to_string())?;
        return Ok(());
    }
    if args.iter().any(|a| a == "--fixture-interrupt") {
        fs::rename(&actual, root.join("AgentCD.old.exe")).map_err(|e| e.to_string())?;
        fs::write(root.join("interrupted.txt"), b"between renames").map_err(|e| e.to_string())?;
        std::thread::sleep(Duration::from_secs(30));
        return Ok(());
    }
    let after = startup.is_after_update();
    if args.iter().any(|arg| arg == "--fixture-wait-ready") {
        fs::write(root.join("recovered-before-ready.txt"), b"recovered")
            .map_err(|e| e.to_string())?;
        let started = std::time::Instant::now();
        while !root.join("allow-ready.txt").exists() {
            if started.elapsed() > Duration::from_secs(10) {
                return Err("fixture readiness timeout".into());
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    startup.signal_ready().map_err(|e| format!("{e:?}"))?;
    fs::write(
        root.join(if after { "new-ready.txt" } else { "booted.txt" }),
        b"ready",
    )
    .map_err(|e| e.to_string())?;
    if after {
        std::thread::sleep(Duration::from_millis(1500));
    }
    Ok(())
}
