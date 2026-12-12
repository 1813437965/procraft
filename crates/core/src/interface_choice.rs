//! Which interface an app with two of them starts on: the full one (the tablet's) or the phone's.
//! One app carries both; each download starts on its own (the build's default) until the person
//! picks the other, and the pick holds across runs. Both interfaces read and write the same file
//! (one line, `full` or `phone`, in the app's own folder), so a switch made in either is the one
//! the next start finds.

use std::path::{Path, PathBuf};

use crate::MobileError;

/// The file the choice is kept in, inside the folder the app names.
pub const INTERFACE_CHOICE_FILE: &str = "interface.txt";

/// The interfaces an app can start on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum InterfaceChoice {
    /// The full interface, made for tablets.
    Full,
    /// The phone interface.
    Phone,
}

/// The interface chosen, as kept in `folder`: `build_default` (the download's own) until one is
/// picked, and where the file is missing, unreadable or holds anything else.
#[uniffi::export]
pub fn interface_choice(folder: String, build_default: InterfaceChoice) -> InterfaceChoice {
    std::fs::read(file(&folder)).ok().and_then(|b| read_choice(&String::from_utf8_lossy(&b))).unwrap_or(build_default)
}

/// Keeps `choice` in `folder` for the next start, written whole (never half a line); why not, if
/// it couldn't be (the choice then holds only for this switch).
#[uniffi::export]
pub fn set_interface_choice(folder: String, choice: InterfaceChoice) -> Option<String> {
    let path = file(&folder);
    let written = crate::project::write_atomically(&path, |tmp| {
        std::fs::write(tmp, written_choice(choice)).map_err(|e| crate::project::file_error("keeping the interface", e))
    });
    written.err().map(|e: MobileError| {
        log::warn!("keeping the interface chosen: {e}");
        e.to_string()
    })
}

/// The other interface: what a switch from `choice` goes to.
#[uniffi::export]
pub fn other_interface(choice: InterfaceChoice) -> InterfaceChoice {
    match choice {
        InterfaceChoice::Full => InterfaceChoice::Phone,
        InterfaceChoice::Phone => InterfaceChoice::Full,
    }
}

fn file(folder: &str) -> PathBuf {
    Path::new(folder).join(INTERFACE_CHOICE_FILE)
}

/// The choice a file's text names (its first word, any case), if it names one.
fn read_choice(text: &str) -> Option<InterfaceChoice> {
    match text.split_whitespace().next()?.to_ascii_lowercase().as_str() {
        "full" => Some(InterfaceChoice::Full),
        "phone" => Some(InterfaceChoice::Phone),
        _ => None,
    }
}

fn written_choice(choice: InterfaceChoice) -> &'static str {
    match choice {
        InterfaceChoice::Full => "full\n",
        InterfaceChoice::Phone => "phone\n",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder of its own for each test, empty, removed as the test ends.
    struct Folder(PathBuf);

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn folder(name: &str) -> (Folder, String) {
        let dir = std::env::temp_dir().join(format!("procraft-interface-choice-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.to_str().unwrap().to_owned();
        (Folder(dir), path)
    }

    #[test]
    fn each_download_starts_on_its_own_interface_until_one_is_picked() {
        let (_dir, f) = folder("starts");
        assert_eq!(interface_choice(f.clone(), InterfaceChoice::Full), InterfaceChoice::Full);
        assert_eq!(interface_choice(f, InterfaceChoice::Phone), InterfaceChoice::Phone);
    }

    #[test]
    fn a_pick_holds_for_the_next_start_whichever_download_reads_it() {
        let (_dir, f) = folder("holds");
        assert_eq!(set_interface_choice(f.clone(), InterfaceChoice::Phone), None);
        assert_eq!(interface_choice(f.clone(), InterfaceChoice::Full), InterfaceChoice::Phone);
        assert_eq!(set_interface_choice(f.clone(), InterfaceChoice::Full), None);
        assert_eq!(interface_choice(f.clone(), InterfaceChoice::Phone), InterfaceChoice::Full);
        // one line, and nothing left beside it
        assert_eq!(std::fs::read_to_string(file(&f)).unwrap(), "full\n");
        assert_eq!(std::fs::read_dir(&f).unwrap().count(), 1);
    }

    #[test]
    fn a_damaged_or_strange_file_falls_back_to_the_downloads_own() {
        let (_dir, f) = folder("damaged");
        for junk in [&b""[..], b"\n", b"tablet\n", b"\xff\xfe\x00", b"phonephone", b"   "] {
            std::fs::write(file(&f), junk).unwrap();
            assert_eq!(interface_choice(f.clone(), InterfaceChoice::Full), InterfaceChoice::Full, "{junk:?}");
            assert_eq!(interface_choice(f.clone(), InterfaceChoice::Phone), InterfaceChoice::Phone, "{junk:?}");
        }
        // read leniently: case, spaces, a Windows line end, words after it
        for kept in ["PHONE", "  phone\r\n", "phone full", "Phone\n# picked in Prefs"] {
            std::fs::write(file(&f), kept).unwrap();
            assert_eq!(interface_choice(f.clone(), InterfaceChoice::Full), InterfaceChoice::Phone, "{kept:?}");
        }
    }

    #[test]
    fn a_choice_that_cant_be_kept_is_told_and_the_file_is_left_whole() {
        let (_dir, f) = folder("told");
        assert_eq!(set_interface_choice(f.clone(), InterfaceChoice::Phone), None);
        // a folder that isn't there: told, not panicked over
        let gone = Path::new(&f).join("missing").to_str().unwrap().to_owned();
        assert!(set_interface_choice(gone.clone(), InterfaceChoice::Full).is_some());
        assert_eq!(interface_choice(gone, InterfaceChoice::Phone), InterfaceChoice::Phone);
        // the file a directory: the write fails, the choice read before stays what it was
        let (_dir2, g) = folder("told-dir");
        std::fs::create_dir(file(&g)).unwrap();
        assert!(set_interface_choice(g.clone(), InterfaceChoice::Phone).is_some());
        assert_eq!(interface_choice(g, InterfaceChoice::Full), InterfaceChoice::Full);
    }

    #[test]
    fn a_switch_goes_to_the_other_interface() {
        assert_eq!(other_interface(InterfaceChoice::Full), InterfaceChoice::Phone);
        assert_eq!(other_interface(InterfaceChoice::Phone), InterfaceChoice::Full);
    }

    /// A switch takes the brush in use along: the full interface keeps its choices as it closes
    /// the artwork (`keep_brush_choices`), the phone's keeps its library as it leaves one
    /// (`keep_brushes`), and each opens the brushes folder (`open_brushes`) as an artwork opens,
    /// so the interface switched to paints with the brush the other had.
    #[test]
    fn a_switch_takes_the_brush_in_use_along() {
        let (_f, dir) = folder("brush-along");
        let brushes = format!("{dir}/brushes");
        let full = crate::CanvasSession::new(64, 64);
        assert!(!full.open_brushes(brushes.clone()), "a first start: the library as it ships");
        let set = full.brush_library().iter().position(|s| s.brushes.len() > 2).unwrap() as u32;
        assert!(full.select_brush(set, 2));
        let chosen = full.current_brush();
        assert!(full.keep_brush_choices(brushes.clone()));

        let phone = crate::CanvasSession::new(64, 64);
        phone.open_brushes(brushes.clone());
        let carried = phone.current_brush();
        assert_eq!((carried.set, carried.index, carried.name.clone()), (chosen.set, chosen.index, chosen.name.clone()));

        // and back, another brush chosen on the phone's interface
        assert!(phone.select_brush(set, 1));
        let chosen = phone.current_brush();
        assert!(phone.keep_brushes(brushes.clone()));
        let full = crate::CanvasSession::new(64, 64);
        assert!(full.open_brushes(brushes));
        let carried = full.current_brush();
        assert_eq!((carried.set, carried.index, carried.name), (chosen.set, chosen.index, chosen.name));
    }
}
