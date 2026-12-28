fn attach_parent_console() {
    #[cfg(windows)]
    unsafe {
        extern "system" {
            fn AttachConsole(dw_process_id: u32) -> i32;
            fn AllocConsole() -> i32;
        }
        const ATTACH_PARENT_PROCESS: u32 = 0xFFFF_FFFF;
        if AttachConsole(ATTACH_PARENT_PROCESS) == 0 {
            let _ = AllocConsole();
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let version = args.iter().any(|a| a == "--version" || a == "-V");
    let self_test = args.iter().any(|a| a == "--self-test");
    if version || self_test {
        attach_parent_console();
    }
    if version {
        println!(
            "{} {}",
            vise_studio_lib::APP_NAME,
            vise_studio_lib::APP_VERSION
        );
        return;
    }
    if self_test {
        match vise_studio_lib::run_self_test() {
            Ok(report) => {
                println!("{report}");
            }
            Err(err) => {
                eprintln!("self-test FAILED: {err}");
                std::process::exit(1);
            }
        }
        return;
    }
    vise_studio_lib::run();
}
