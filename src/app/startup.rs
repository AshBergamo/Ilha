use super::*;
use crate::i18n::tr;
use windows::Win32::System::Registry::*;

pub(super) const COMMAND: u32 = 246;
const RUN: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const NAME: PCWSTR = w!("IlhaPessoal.Obsidiana");

fn command(exe: &std::path::Path) -> Result<Vec<u16>> {
    let mut value = vec![b'"' as u16];
    value.extend(exe.as_os_str().encode_wide());
    value.extend("\" --login\0".encode_utf16());
    if value.len() > 261 || !exe.is_absolute() {
        return Err(Error::new(
            E_INVALIDARG,
            tr("Caminho de inicialização inválido."),
        ));
    }
    Ok(value)
}

pub(super) fn enabled() -> Result<bool> {
    let mut buf = [0u16; 262];
    let mut bytes = size_of_val(&buf) as u32;
    let result = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            RUN,
            NAME,
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut bytes),
        )
    };
    if result == ERROR_FILE_NOT_FOUND || result == ERROR_PATH_NOT_FOUND {
        return Ok(false);
    }
    result.ok()?;
    if buf[..(bytes as usize / 2)] != command(&std::env::current_exe()?)? {
        return Err(Error::new(E_FAIL, tr("Outra cópia já está registrada.")));
    }
    Ok(true)
}

pub(super) fn set(on: bool) -> Result<()> {
    if enabled()? == on {
        return Ok(());
    }
    unsafe {
        if on {
            let value = command(&std::env::current_exe()?)?;
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                RUN,
                NAME,
                REG_SZ.0,
                Some(value.as_ptr().cast()),
                (value.len() * 2) as u32,
            )
            .ok()?;
        } else {
            RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, NAME).ok()?;
        }
    }
    if enabled()? != on {
        return Err(Error::new(
            E_FAIL,
            tr("Falha ao confirmar a inicialização."),
        ));
    }
    Ok(())
}

#[test]
fn login_quotes_path_and_respects_windows_limit() {
    let value = command(std::path::Path::new(r"C:\Ilha Pessoal\Ilha.exe")).unwrap();
    assert_eq!(
        String::from_utf16(&value).unwrap(),
        "\"C:\\Ilha Pessoal\\Ilha.exe\" --login\0"
    );
    assert!(command(std::path::Path::new("ilha.exe")).is_err());
    assert!(command(std::path::Path::new(&format!("C:\\{}", "x".repeat(259)))).is_err());
}
