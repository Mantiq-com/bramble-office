//! File dialogs: the system's own on desktops (rfd). On Android the system file picker answers
//! later, after the app has gone on drawing: picked files arrive as dropped files, and a save
//! goes to a copy in the app's own folder that is written to the chosen place (android.rs).

#[cfg(target_os = "android")]
pub use crate::android::FileDialog;
#[cfg(target_arch = "wasm32")]
pub use crate::web::files::FileDialog;
#[cfg(not(any(target_os = "android", target_arch = "wasm32")))]
pub use rfd::FileDialog;

/// A file dialog that starts in this app's folder of the synced Bramble folder while sync is on
/// (the `sync` feature; otherwise where the system starts it).
pub fn dialog() -> FileDialog {
    let d = FileDialog::new();
    #[cfg(feature = "sync")]
    if let Some(dir) = crate::sync::dialog_dir() {
        return d.set_directory(dir);
    }
    d
}
