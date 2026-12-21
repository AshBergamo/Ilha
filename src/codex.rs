use std::{
    io::{BufRead, BufReader, Read, Write},
    os::windows::{io::AsRawHandle, process::CommandExt},
    path::PathBuf,
    process::{Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};
use windows::{
    core::{h, w, HSTRING, PWSTR},
    Data::Json::JsonObject,
    Win32::{
        Foundation::{HANDLE, WAIT_OBJECT_0},
        Storage::Packaging::Appx::{GetPackagePathByFullName, GetPackagesByPackageFamily},
        System::Threading::{WaitForSingleObject, CREATE_NO_WINDOW},
    },
};

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Window {
    pub remaining: u8,
    pub minutes: u32,
    pub reset: Option<u64>,
}

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub primary: Option<Window>,
    pub secondary: Option<Window>,
}

fn limits(result: &JsonObject) -> Option<Limits> {
    let bucket = match result.GetNamedObject(h!("rateLimitsByLimitId")) {
        Ok(map) => map.GetNamedObject(h!("codex")).ok()?,
        Err(_) => {
            let legacy = result.GetNamedObject(h!("rateLimits")).ok()?;
            if legacy.GetNamedString(h!("limitId")).ok()? != "codex" {
                return None;
            }
            legacy
        }
    };
    let window = |key| {
        let item = bucket.GetNamedObject(key).ok()?;
        let used = item.GetNamedNumber(h!("usedPercent")).ok()?;
        let minutes = item.GetNamedNumber(h!("windowDurationMins")).ok()?;
        if !(0.0..=100.0).contains(&used)
            || !(1.0..=u32::MAX as f64).contains(&minutes)
            || minutes.fract() != 0.0
        {
            return None;
        }
        Some(Window {
            remaining: (100.0 - used).round() as u8,
            minutes: minutes as u32,
            reset: item
                .GetNamedNumber(h!("resetsAt"))
                .ok()
                .filter(|t| *t > 0.0 && *t < u64::MAX as f64 && t.fract() == 0.0)
                .map(|t| t as u64),
        })
    };
    let primary = window(h!("primary"));
    let secondary = window(h!("secondary"));
    (primary.is_some() || secondary.is_some()).then_some(Limits { primary, secondary })
}

const EVENTS: [&str; 7] = [
    "userPromptSubmit",
    "preModelRequest",
    "preToolUse",
    "postToolUse",
    "permissionRequest",
    "stop",
    "interrupt",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Connector {
    Ready,
    Review,
    Disabled,
    Incomplete,
}

fn connector(result: &JsonObject) -> Option<Connector> {
    let groups = result.GetNamedArray(h!("data")).ok()?;
    let mut verified = [false; EVENTS.len()];
    let mut missing = Connector::Incomplete;
    for i in 0..groups.Size().ok()? {
        let hooks = groups
            .GetObjectAt(i)
            .ok()?
            .GetNamedArray(h!("hooks"))
            .ok()?;
        for j in 0..hooks.Size().ok()? {
            let hook = hooks.GetObjectAt(j).ok()?;
            let Ok(command) = hook.GetNamedString(h!("command")) else {
                continue;
            };
            let command = command.to_string_lossy().to_ascii_lowercase();
            let Some(path) = command.trim().strip_suffix(" --evento-codex") else {
                continue;
            };
            let path = path.trim_end_matches(['\'', '"']);
            if !path.ends_with(r"\ilha.exe") && !path.ends_with(r"\obsidiana.exe") {
                continue;
            }
            let event = hook.GetNamedString(h!("eventName")).ok()?;
            let Some(index) = EVENTS.iter().position(|name| event == *name) else {
                continue;
            };
            match hook
                .GetNamedString(h!("trustStatus"))
                .ok()?
                .to_string_lossy()
                .as_str()
            {
                "modified" | "untrusted" => missing = Connector::Review,
                "trusted" | "managed" => {
                    if hook.GetNamedBoolean(h!("enabled")).ok()? {
                        verified[index] = true;
                    } else if missing != Connector::Review {
                        missing = Connector::Disabled;
                    }
                }
                _ => return None,
            }
        }
    }
    Some(if verified.into_iter().all(|ok| ok) {
        Connector::Ready
    } else {
        missing
    })
}

// Resolve the signed desktop package registered for this user, never a shell alias or PATH entry.
pub fn installed() -> bool {
    executable().is_some()
}

fn executable() -> Option<PathBuf> {
    let mut names = [PWSTR::null(); 8];
    let mut buffer = [0u16; 2048];
    let mut count = names.len() as u32;
    let mut size = buffer.len() as u32;
    unsafe {
        GetPackagesByPackageFamily(
            w!("OpenAI.Codex_2p2nqsd0c76g0"),
            &mut count,
            Some(names.as_mut_ptr()),
            &mut size,
            Some(PWSTR(buffer.as_mut_ptr())),
        )
        .ok()
        .ok()?;
        for &name in &names[..count as usize] {
            let mut path = [0u16; 1024];
            let mut len = path.len() as u32;
            if GetPackagePathByFullName(name, &mut len, Some(PWSTR(path.as_mut_ptr()))).is_ok() {
                let folder = String::from_utf16(&path[..len.checked_sub(1)? as usize]).ok()?;
                let exe = PathBuf::from(folder).join(r"app\resources\codex.exe");
                if exe.is_file() {
                    return Some(exe);
                }
            }
        }
    }
    None
}

const INIT: &str = concat!(
    r#"{"id":1,"method":"initialize","params":{"clientInfo":{"name":"ilha","version":""#,
    env!("CARGO_PKG_VERSION"),
    "\"}}}\n"
);
const REQUESTS: &[u8] = br#"{"method":"initialized","params":{}}
{"id":2,"method":"account/rateLimits/read","params":{}}
{"id":3,"method":"hooks/list","params":{}}
"#;

/// Call on a background thread with WinRT initialized. Never log responses or persist commands.
pub fn read() -> (Option<Limits>, Option<Connector>) {
    let Some(exe) = executable() else {
        return (None, None);
    };
    let Ok(mut child) = Command::new(&exe)
        .args(["app-server", "--listen", "stdio://"])
        .current_dir(exe.parent().unwrap())
        .creation_flags(CREATE_NO_WINDOW.0)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    else {
        return (None, None);
    };
    let mut result = (None, None);
    let mut input = child.stdin.take().unwrap();
    let output = child.stdout.take().unwrap();
    let (tx, rx) = mpsc::sync_channel(8);
    // Bound both the bytes retained and time waiting for a missing or unsupported RPC.
    let deadline = Instant::now() + Duration::from_secs(8);
    let reader = thread::Builder::new().spawn(move || {
        for line in BufReader::new(output.take(1024 * 1024))
            .lines()
            .map_while(Result::ok)
        {
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    if reader.is_ok() && input.write_all(INIT.as_bytes()).is_ok() {
        let mut got_limits = false;
        let mut got_hooks = false;
        while let Some(left) = deadline.checked_duration_since(Instant::now()) {
            let Ok(line) = rx.recv_timeout(left) else {
                break;
            };
            let Ok(response) = JsonObject::Parse(&HSTRING::from(line)) else {
                continue;
            };
            let data = response.GetNamedObject(h!("result")).ok();
            match response.GetNamedNumber(h!("id")) {
                Ok(1.0) => {
                    if data.is_none() || input.write_all(REQUESTS).is_err() {
                        break;
                    }
                }
                Ok(2.0) => {
                    got_limits = true;
                    result.0 = data.as_ref().and_then(limits);
                }
                Ok(3.0) => {
                    got_hooks = true;
                    result.1 = data.as_ref().and_then(connector);
                }
                _ => {}
            }
            if got_limits && got_hooks {
                break;
            }
        }
    }
    drop(input);
    drop(rx);
    let process = HANDLE(child.as_raw_handle());
    if unsafe { WaitForSingleObject(process, 750) } != WAIT_OBJECT_0 {
        let _ = child.kill();
        unsafe { WaitForSingleObject(process, 750) };
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    // Keep the windows crate's process-wide JSON factory alive across test threads.
    #[test]
    fn selects_only_codex_and_uses_the_actual_window_lengths() {
        let result = JsonObject::Parse(h!(r#"{
            "rateLimits":{"limitId":"codex","primary":{"usedPercent":100,"windowDurationMins":300}},
            "rateLimitsByLimitId":{"codex":{"primary":{"usedPercent":13,"windowDurationMins":10080,"resetsAt":1800000000},"secondary":null}}
        }"#)).unwrap();
        assert_eq!(
            limits(&result),
            Some(Limits {
                primary: Some(Window {
                    remaining: 87,
                    minutes: 10080,
                    reset: Some(1800000000)
                }),
                secondary: None,
            })
        );
        let legacy = JsonObject::Parse(h!(r#"{"rateLimits":{"limitId":"codex","primary":{"usedPercent":-2,"windowDurationMins":300},"secondary":{"usedPercent":100,"windowDurationMins":10080}}}"#)).unwrap();
        let parsed = limits(&legacy).unwrap();
        assert!(parsed.primary.is_none());
        assert_eq!(parsed.secondary.unwrap().remaining, 0);
        let other = JsonObject::Parse(h!(r#"{"rateLimits":{"limitId":"other","primary":{"usedPercent":2,"windowDurationMins":300}}}"#)).unwrap();
        assert!(limits(&other).is_none());
    }

    #[test]
    fn connector_distinguishes_missing_disabled_and_untrusted_commands() {
        let hooks = EVENTS.map(|event| format!(r#"{{"eventName":"{event}","command":"C:\\Ilha.exe --evento-codex","trustStatus":"trusted","enabled":true}}"#)).join(",");
        let check = |items: &str| {
            let text = format!(r#"{{"data":[{{"hooks":[{items}]}}]}}"#);
            connector(&JsonObject::Parse(&HSTRING::from(text)).unwrap())
        };
        use Connector::*;
        assert_eq!(check(&hooks), Some(Ready));
        assert_eq!(
            check(&hooks.replace(r"C:\\Ilha.exe", r"& 'C:\\Minha Ilha\\Obsidiana.exe'")),
            Some(Ready)
        );
        assert_eq!(
            check(&hooks.replacen("trusted", "modified", 1)),
            Some(Review)
        );
        assert_eq!(check(&hooks.replacen("true", "false", 1)), Some(Disabled));
        assert_eq!(
            check(&hooks.replacen("Ilha.exe", "Other.exe", 1)),
            Some(Incomplete)
        );
        assert_eq!(check(""), Some(Incomplete));
    }
}
