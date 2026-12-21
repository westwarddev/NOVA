// Prevents an additional console window on Windows in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // A measurement of NOVA's speech models runs in its own process (see speech::probe).
    let args: Vec<String> = std::env::args().collect();
    if let Some(at) = args.iter().position(|a| a == "--speech-probe") {
        std::process::exit(nova_lib::speech_probe(args.get(at + 1).map(String::as_str).unwrap_or("{}")));
    }
    // NOVA's speech models run in processes of their own, which end when idle (see speech::helper).
    if args.iter().any(|a| a == nova_lib::speech::helper::FLAG) {
        std::process::exit(nova_lib::speech_helper());
    }
    // Clearing Windows' temporary folder needs administrator rights: Windows starts NOVA once
    // more for just that, after asking the user (see tidyup).
    if args.iter().any(|a| a == nova_lib::TIDY_ELEVATED_FLAG) {
        std::process::exit(nova_lib::tidy_elevated());
    }
    // The arrow on shortcuts and the icons of all accounts: the same way, for a few jobs that
    // have a name (see windows_look::icons).
    if let Some(at) = args.iter().position(|a| a == nova_lib::WINDOWS_LOOK_ADMIN_FLAG) {
        std::process::exit(nova_lib::windows_look_admin(&args[at + 1..]));
    }
    // NOVA is being removed: Windows gets back what NOVA changed about it, then this ends.
    if args.iter().any(|a| a == nova_lib::RESTORE_WINDOWS_FLAG) {
        std::process::exit(nova_lib::restore_windows(&args));
    }
    // While NOVA's dock has the taskbar's place, a tiny NOVA waits for this one to end and
    // gives the taskbar back if NOVA couldn't (see dock::taskbar).
    if let Some(at) = args.iter().position(|a| a == nova_lib::DOCK_GUARD_FLAG) {
        if let Some(pid) = args.get(at + 1).and_then(|pid| pid.parse::<u32>().ok()) {
            nova_lib::dock_guard(pid);
        }
        std::process::exit(0);
    }
    nova_lib::run();
}
