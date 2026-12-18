//! A direct Steam game launch needs an active client session for sign-in.

#[cfg(any(windows, test))]
#[derive(Debug, PartialEq, Eq)]
enum Client {
    Stopped,
    Starting,
    Ready,
}

/// Steam can leave stale registry values behind. Match its current user's
/// ActiveProcess PID to a live steam.exe before trusting ActiveUser.
#[cfg(any(windows, test))]
fn client_state(tasks: &str, registry: &str) -> Client {
    let dword = |key: &str| {
        registry.lines().find_map(|line| {
            let mut fields = line.split_whitespace();
            if !fields.next()?.eq_ignore_ascii_case(key) || fields.next()? != "REG_DWORD" {
                return None;
            }
            u32::from_str_radix(fields.next()?.strip_prefix("0x")?, 16).ok()
        })
    };
    let pid = dword("pid").unwrap_or(0);
    let mut state = Client::Stopped;
    for row in tasks.lines() {
        let mut fields = row.trim().trim_matches('"').split("\",\"");
        if fields
            .next()
            .is_some_and(|s| s.eq_ignore_ascii_case("steam.exe"))
        {
            state = Client::Starting;
            if pid != 0
                && fields.next().and_then(|s| s.parse().ok()) == Some(pid)
                && dword("ActiveUser").is_some_and(|user| user != 0)
            {
                return Client::Ready;
            }
        }
    }
    state
}

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[cfg(windows)]
fn probe() -> Result<Client, String> {
    use std::os::windows::process::CommandExt;
    use std::process::Command;
    let tasks = Command::new("tasklist")
        .args(["/FO", "CSV", "/NH", "/FI", "IMAGENAME eq steam.exe"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("Could not check whether Steam is running: {e}"))?;
    if !tasks.status.success() {
        return Err("Could not check whether Steam is running. Open Steam and try again.".into());
    }
    // This key may be missing until the client has started.
    let registry = Command::new("reg")
        .args(["query", r"HKCU\Software\Valve\Steam\ActiveProcess"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("Could not check Steam sign-in: {e}"))?;
    Ok(client_state(
        &String::from_utf8_lossy(&tasks.stdout),
        &String::from_utf8_lossy(&registry.stdout),
    ))
}

#[cfg(windows)]
fn start_client() -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    use std::path::PathBuf;
    let defaults = ["ProgramFiles(x86)", "ProgramFiles"]
        .into_iter()
        .filter_map(std::env::var_os)
        .map(|dir| PathBuf::from(dir).join("Steam"));
    let exe = crate::steam_install_dir()
        .into_iter()
        .chain(defaults)
        .map(|dir| dir.join("steam.exe"))
        .find(|path| path.is_absolute() && path.is_file())
        .ok_or("Steam was not found. Open Steam, sign in and try again.")?;
    std::process::Command::new(exe)
        .arg("-silent")
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| format!("Could not start Steam: {e}. Open Steam, sign in and try again."))?;
    Ok(())
}

#[cfg(any(windows, test))]
fn wait_for_client(
    mut check: impl FnMut() -> Result<Client, String>,
    start: impl FnOnce() -> Result<(), String>,
    mut retry: impl FnMut() -> bool,
) -> Result<(), String> {
    match check()? {
        Client::Ready => return Ok(()),
        Client::Stopped => start()?,
        Client::Starting => {}
    }
    while retry() {
        if check()? == Client::Ready {
            return Ok(());
        }
    }
    Err("Steam is not ready. Finish signing in to Steam, then try again.".into())
}

/// Call on a blocking worker. Never ask the Steam client to launch the game.
#[cfg(windows)]
pub(crate) fn ensure_ready() -> Result<(), String> {
    use std::time::{Duration, Instant};
    let deadline = Instant::now() + Duration::from_secs(30);
    wait_for_client(probe, start_client, || {
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(500));
        true
    })
}

#[cfg(not(windows))]
pub(crate) fn ensure_ready() -> Result<(), String> {
    Err("Direct Steam launch requires Windows.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Read-only smoke test against a real install. Neither EXE is started.
    #[cfg(windows)]
    #[test]
    #[ignore = "requires an installed CU5 Steam game and a signed-in Steam client"]
    fn installed_cu5_steam_launch_command() {
        let (root, platform) = crate::find_game_install().expect("game install");
        let exe = crate::binaries_dir(&root).join(crate::GAME_EXE);
        let launch = crate::LaunchContext::new(Default::default(), Some((root, platform)));
        assert!(launch.status.eac_present && launch.direct() && launch.prepare_mods());
        let mut checked = false;
        let cmd = launch
            .command(|| {
                assert_eq!(probe()?, Client::Ready);
                checked = true;
                Ok(())
            })
            .unwrap();
        assert!(checked);
        assert_eq!(cmd.get_program(), exe.as_os_str());
        assert_eq!(cmd.get_args().collect::<Vec<_>>(), ["-noeac"]);
        for name in ["SteamAppId", "SteamGameId"] {
            assert!(cmd.get_envs().any(|(key, val)| {
                key == name && val == Some(std::ffi::OsStr::new(crate::STEAM_APP_ID))
            }));
        }
    }

    #[test]
    fn steam_must_be_running_and_signed_in_with_the_registered_pid() {
        let tasks = "\"STEAM.EXE\",\"4120\",\"Console\",\"1\",\"212,404 K\"\r\n";
        let registry =
            "    pid    REG_DWORD    0x1018\r\n    ActiveUser    REG_DWORD    0x1234\r\n";
        assert_eq!(client_state(tasks, registry), Client::Ready);
        assert_eq!(client_state(tasks, ""), Client::Starting);
        assert_eq!(
            client_state(tasks, &registry.replace("0x1234", "0x0")),
            Client::Starting
        );
        assert_eq!(
            client_state(tasks, &registry.replace("0x1018", "0x10")),
            Client::Starting
        );
        assert_eq!(
            client_state("\"steamwebhelper.exe\",\"4120\"", registry),
            Client::Stopped
        );
    }

    #[test]
    fn signed_in_client_needs_no_start_or_wait() {
        assert_eq!(
            wait_for_client(|| Ok(Client::Ready), || panic!(), || panic!()),
            Ok(())
        );
    }

    #[test]
    fn cold_start_opens_only_once_and_waits_for_sign_in() {
        use Client::*;
        let mut states = [Stopped, Stopped, Starting, Ready].into_iter();
        let mut started = false;
        let result = wait_for_client(
            || Ok(states.next().unwrap()),
            || {
                started = true;
                Ok(())
            },
            || true,
        );
        assert_eq!(result, Ok(()));
        assert!(started && states.next().is_none());
    }

    #[test]
    fn timeout_and_errors_stop_the_launch() {
        let timed_out = wait_for_client(|| Ok(Client::Starting), || panic!(), || false);
        assert!(timed_out.unwrap_err().contains("signing in"));
        let failed = wait_for_client(|| Ok(Client::Stopped), || Err("start".into()), || panic!());
        assert_eq!(failed, Err("start".into()));
        let failed = wait_for_client(|| Err("probe".into()), || panic!(), || panic!());
        assert_eq!(failed, Err("probe".into()));
    }
}
