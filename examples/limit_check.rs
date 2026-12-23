//! Windows check of the RTSS frame limit without a game: applies a limit to a made-up game's
//! profile, adds the background limit, restores both, and compares the profile folder with what
//! was there before. Run it as a normal user, with RTSS running. Exit code 1: something differs.
//! cargo run --example limit_check -- <RTSS.exe>
#[cfg(windows)]
fn main() {
    use std::{collections::BTreeMap, fs, path::Path, time::Instant};
    use victus::win::{device, guard_process, limiter};
    const GAME: &str = "victus-limit-check.exe";
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).is_some_and(|a| a.starts_with("--")) {
        return victus::win::entry::main();
    }
    let rtss = args.get(1).expect("path of RTSS.exe");
    let folder = Path::new(rtss).parent().unwrap().join("Profiles");
    let files = || -> BTreeMap<String, Vec<u8>> {
        let list = fs::read_dir(&folder).expect("profiles").flatten();
        list.filter(|f| f.path().is_file()).map(|f| (f.file_name().to_string_lossy().into(), fs::read(f.path()).unwrap())).collect()
    };
    let limit = || -> Vec<String> {
        let text = fs::read(folder.join(format!("{GAME}.cfg"))).unwrap_or_default();
        let text = String::from_utf8_lossy(&text).into_owned();
        text.lines().filter(|l| l.starts_with("Limit")).map(str::to_owned).collect()
    };
    // Recovery records go to a folder of this check, not to the installed program's.
    let data = std::env::temp_dir().join(format!("victus-limit-check-{}", std::process::id()));
    fs::create_dir(&data).expect("data folder");
    device::set_root(data.clone());
    println!("administrator: {} | silent elevation: {}", guard_process::privileged(), guard_process::elevates_silently());
    let before = files();
    assert!(!before.contains_key(&format!("{GAME}.cfg")), "left by an earlier check");
    let mut ok = true;
    let mut step = |name: &str, want: &str, run: &dyn Fn() -> Result<String, String>| {
        let start = Instant::now();
        let result = run();
        ok &= result.as_ref().is_ok_and(|s| s.contains(want));
        println!("{name}: {result:?} in {} ms | {:?}", start.elapsed().as_millis(), limit());
    };
    step("apply 120", "verified at 120", &|| limiter::apply(rtss, GAME, 120));
    step("background 30", "verified at 30", &|| limiter::temporary(rtss, GAME, 120, 30));
    step("back to 120", "restored", &|| limiter::undo_temporary(rtss));
    step("restore", "restored", &|| limiter::restore(rtss));
    let same = files() == before;
    println!("profile folder as before: {same}");
    let _ = fs::remove_dir_all(&data);
    std::process::exit(!(ok && same) as i32);
}
#[cfg(not(windows))]
fn main() {}
