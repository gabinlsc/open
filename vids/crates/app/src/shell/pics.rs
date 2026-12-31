//! Ouvrir un fichier dans OpenPics, là où il est installé.

use std::path::Path;
use std::process::Command;

/// Lance ce programme sur ce fichier.
fn start(program: &Path, file: &Path) -> bool {
    Command::new(program).arg(file).spawn().is_ok()
}

/// Rend faux si OpenPics est introuvable. `known` : le programme choisi une fois par l'utilisateur.
pub fn open(file: &Path, known: Option<&Path>) -> bool {
    if known.is_some_and(|p| p.is_file() && start(p, file)) {
        return true;
    }
    #[cfg(windows)]
    {
        // Là où l'installeur le pose, ou à côté de Vids quand les deux sont en version portable.
        let own = std::env::var_os("LOCALAPPDATA").map(|d| Path::new(&d).join("OpenPics"));
        let near = std::env::current_exe().ok().and_then(|p| Some(p.parent()?.parent()?.join("OpenPics")));
        for dir in [own, near].into_iter().flatten() {
            let program = dir.join("openpics.exe");
            if program.is_file() && start(&program, file) {
                return true;
            }
        }
        associated(file)
    }
    #[cfg(not(windows))]
    false
}

/// Le programme que Windows associe à ce fichier : c'est ainsi que se lance une appli du Microsoft Store.
#[cfg(windows)]
fn associated(file: &Path) -> bool {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::Shell::{SEE_MASK_FLAG_NO_UI, SHELLEXECUTEINFOW, ShellExecuteExW};
    let path: Vec<u16> = file.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: la structure est à nous, sa taille est annoncée, et le chemin vit jusqu'à la fin de l'appel.
    unsafe {
        let mut info: SHELLEXECUTEINFOW = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
        // Sans fenêtre de Windows : si rien n'est associé, c'est Vids qui l'explique.
        info.fMask = SEE_MASK_FLAG_NO_UI;
        info.lpFile = path.as_ptr();
        info.nShow = 1;
        ShellExecuteExW(&mut info) != 0
    }
}
