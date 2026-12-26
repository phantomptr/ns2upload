//! Starting together with the computer: an entry of this user's own, which each system keeps in its own way.
use std::path::PathBuf;
use std::sync::Mutex;

use ns2_core::Res;

pub struct Autostart {
    /// The entry; on Windows it is a value in the registry instead.
    #[cfg_attr(windows, allow(dead_code))]
    file: PathBuf,
    /// The program and what it is started with.
    command: Vec<String>,
    /// Asked for once: the page looks every second.
    on: Mutex<bool>,
}

/// Each part in quotes, as the specification of these files wants it: once for the command, once for the file.
#[cfg_attr(windows, allow(dead_code))]
fn desktop(command: &[String]) -> String {
    let quoted = |s: &String| {
        let s: String = s.chars().flat_map(|c| "\"`$\\".contains(c).then_some('\\').into_iter().chain([c])).collect();
        format!("\"{}\"", s.replace('\\', "\\\\").replace('%', "%%"))
    };
    let command: Vec<_> = command.iter().map(quoted).collect();
    format!("[Desktop Entry]\nType=Application\nName=NS2Upload\nComment=Backs up your Switch 2\nExec={}\nTerminal=false\n", command.join(" "))
}
#[cfg_attr(windows, allow(dead_code))]
fn agent(command: &[String]) -> String {
    let text = |s: &String| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let command: String = command.iter().map(|s| format!("    <string>{}</string>\n", text(s))).collect();
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
         <plist version=\"1.0\">\n<dict>\n  <key>Label</key>\n  <string>{LABEL}</string>\n  <key>ProgramArguments</key>\n  <array>\n{command}  </array>\n\
         \x20 <key>RunAtLoad</key>\n  <true/>\n</dict>\n</plist>\n"
    )
}
const LABEL: &str = "com.phantomptr.ns2upload";
/// One line for Windows: a path has no quotes in it, and a \ at the end would hide the closing one.
#[cfg_attr(not(windows), allow(dead_code))]
fn line(command: &[String]) -> String {
    let quoted = |s: &String| format!("\"{s}{}\"", "\\".repeat(s.len() - s.trim_end_matches('\\').len()));
    command.iter().map(quoted).collect::<Vec<_>>().join(" ")
}

impl Autostart {
    /// None where nobody logs in to a screen: on a server, in Docker.
    pub fn new(command: Vec<String>) -> Option<Self> {
        let home = std::env::home_dir()?;
        let file = if cfg!(target_os = "macos") {
            home.join(format!("Library/LaunchAgents/{LABEL}.plist"))
        } else if cfg!(windows) {
            PathBuf::new()
        } else {
            let set = |n: &str| std::env::var_os(n).filter(|v| !v.is_empty());
            set("DISPLAY").or_else(|| set("WAYLAND_DISPLAY"))?;
            set("XDG_CONFIG_HOME").map_or_else(|| home.join(".config"), PathBuf::from).join("autostart/ns2upload.desktop")
        };
        Some(Self::at(file, command))
    }
    pub fn at(file: PathBuf, command: Vec<String>) -> Self {
        let a = Self { file, command, on: Mutex::new(false) };
        *a.on.lock().unwrap() = a.there();
        a
    }
    pub fn is_on(&self) -> bool {
        *self.on.lock().unwrap()
    }
    pub fn set(&self, on: bool) -> Res<()> {
        let mut now = self.on.lock().unwrap();
        if on {
            self.write()?;
        } else if *now {
            self.remove()?;
        }
        *now = on;
        Ok(())
    }
}

#[cfg(not(windows))]
impl Autostart {
    fn there(&self) -> bool {
        self.file.is_file()
    }
    fn write(&self) -> Res<()> {
        let text = if cfg!(target_os = "macos") { agent(&self.command) } else { desktop(&self.command) };
        std::fs::create_dir_all(self.file.parent().ok_or("the entry has no folder")?)?;
        Ok(std::fs::write(&self.file, text)?)
    }
    fn remove(&self) -> Res<()> {
        match std::fs::remove_file(&self.file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        }
    }
}

#[cfg(windows)]
impl Autostart {
    fn reg(&self, what: &str, more: &[&str]) -> Res<bool> {
        use std::os::windows::process::CommandExt;
        const NO_WINDOW: u32 = 0x0800_0000;
        let mut c = std::process::Command::new("reg");
        c.args([what, r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run", "/v", "NS2Upload"]).args(more);
        Ok(c.creation_flags(NO_WINDOW).output()?.status.success())
    }
    fn there(&self) -> bool {
        self.reg("query", &[]).unwrap_or(false)
    }
    fn write(&self) -> Res<()> {
        let ok = self.reg("add", &["/t", "REG_SZ", "/d", &line(&self.command), "/f"])?;
        if ok { Ok(()) } else { Err("Windows did not take the entry".into()) }
    }
    fn remove(&self) -> Res<()> {
        if self.reg("delete", &["/f"])? || !self.there() { Ok(()) } else { Err("Windows did not remove the entry".into()) }
    }
}

/// Lets go of the window that Windows opens for a program without one of its own.
pub fn no_window() {
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        extern "system" {
            fn FreeConsole() -> i32;
            fn SetStdHandle(which: u32, handle: *mut std::ffi::c_void) -> i32;
        }
        // Input, output and errors still lead to the window. Writing there would fail, and a failed `println!` ends the
        // program; with none at all Rust writes to nowhere.
        // SAFETY: both only change where this program's own input and output go, before anything uses them.
        unsafe {
            FreeConsole();
            for which in [-10i32, -11, -12] {
                SetStdHandle(which as u32, std::ptr::null_mut());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(s: &[&str]) -> Vec<String> {
        s.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn each_system_gets_the_command_as_it_is() {
        let odd = all(&["/home/me/My $tuff/100%/ns2upload", "--state", "/a\\b\"c"]);
        // What a desktop makes of it: first the file's own \\, then the command's.
        assert!(desktop(&odd).contains(r#"Exec="/home/me/My \\$tuff/100%%/ns2upload" "--state" "/a\\\\b\\"c""#), "{}", desktop(&odd));
        assert!(agent(&all(&["/A & B/<x>", "--background"])).contains("<string>/A &amp; B/&lt;x&gt;</string>\n    <string>--background</string>"));
        assert_eq!(line(&all(&[r"C:\My Files\ns2upload.exe", "--state", r"D:\"])), r#""C:\My Files\ns2upload.exe" "--state" "D:\\""#);
    }

    #[cfg(not(windows))]
    #[test]
    fn goes_on_and_off() {
        let file = std::env::temp_dir().join(format!("ns2-autostart-{}/deep/entry", std::process::id()));
        let a = Autostart::at(file.clone(), all(&["/ns2upload"]));
        assert!(!a.is_on());
        a.set(false).unwrap();
        a.set(true).unwrap();
        assert!(a.is_on() && std::fs::read_to_string(&file).unwrap().contains("/ns2upload"));
        assert!(Autostart::at(file.clone(), vec![]).is_on(), "also after a new start");
        std::fs::remove_file(&file).unwrap();
        a.set(false).unwrap(); // somebody was faster
        assert!(!a.is_on());
        std::fs::remove_dir_all(file.parent().unwrap().parent().unwrap()).unwrap();
    }
}
