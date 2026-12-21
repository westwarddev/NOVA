//! Into the Recycle Bin, and nowhere else. Windows deletes for good when a drive has no bin
//! (a USB stick, a network drive) or a file is too big for it, and only tells in a dialog.
//! NOVA listens in on the operation instead and calls it off before that happens.

use std::path::Path;

#[cfg(windows)]
pub fn recycle(path: &Path) -> Result<(), String> {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;

    use windows::core::{implement, Error, Ref, HRESULT, HSTRING, PCWSTR};
    use windows::Win32::Foundation::E_ABORT;
    use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
    use windows::Win32::UI::Shell::{
        FileOperation, IFileOperation, IFileOperationProgressSink, IFileOperationProgressSink_Impl, IShellItem, SHCreateItemFromParsingName, FOFX_EARLYFAILURE, FOFX_RECYCLEONDELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_NO_CONNECTED_ELEMENTS, FOF_SILENT,
        TSF_DELETE_RECYCLE_IF_POSSIBLE,
    };

    /// Asked by Windows before each file; everything but deleting is none of its business.
    #[implement(IFileOperationProgressSink)]
    struct OnlyTheBin(Arc<AtomicBool>);

    impl IFileOperationProgressSink_Impl for OnlyTheBin_Impl {
        fn StartOperations(&self) -> windows::core::Result<()> {
            Ok(())
        }
        fn FinishOperations(&self, _: HRESULT) -> windows::core::Result<()> {
            Ok(())
        }
        fn PreRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> windows::core::Result<()> {
            Ok(())
        }
        fn PostRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR, _: HRESULT, _: Ref<IShellItem>) -> windows::core::Result<()> {
            Ok(())
        }
        fn PreMoveItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR) -> windows::core::Result<()> {
            Ok(())
        }
        fn PostMoveItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR, _: HRESULT, _: Ref<IShellItem>) -> windows::core::Result<()> {
            Ok(())
        }
        fn PreCopyItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR) -> windows::core::Result<()> {
            Ok(())
        }
        fn PostCopyItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR, _: HRESULT, _: Ref<IShellItem>) -> windows::core::Result<()> {
            Ok(())
        }
        fn PreDeleteItem(&self, flags: u32, _: Ref<IShellItem>) -> windows::core::Result<()> {
            if flags & TSF_DELETE_RECYCLE_IF_POSSIBLE.0 as u32 != 0 {
                return Ok(());
            }
            // Without this mark Windows is about to delete for good.
            self.0.store(true, Ordering::SeqCst);
            Err(Error::from_hresult(E_ABORT))
        }
        fn PostDeleteItem(&self, _: u32, _: Ref<IShellItem>, _: HRESULT, _: Ref<IShellItem>) -> windows::core::Result<()> {
            Ok(())
        }
        fn PreNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> windows::core::Result<()> {
            Ok(())
        }
        fn PostNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR, _: &PCWSTR, _: u32, _: HRESULT, _: Ref<IShellItem>) -> windows::core::Result<()> {
            Ok(())
        }
        fn UpdateProgress(&self, _: u32, _: u32) -> windows::core::Result<()> {
            Ok(())
        }
        fn ResetTimer(&self) -> windows::core::Result<()> {
            Ok(())
        }
        fn PauseTimer(&self) -> windows::core::Result<()> {
            Ok(())
        }
        fn ResumeTimer(&self) -> windows::core::Result<()> {
            Ok(())
        }
    }

    let refused = Arc::new(AtomicBool::new(false));
    let result = crate::shell::with_com(true, || {
        let run = || -> windows::core::Result<()> {
            // SAFETY: COM is initialized on this thread for the whole closure; every object
            // and string lives until the operation is through.
            unsafe {
                let operation: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
                operation.SetOperationFlags(FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT | FOF_NO_CONNECTED_ELEMENTS | FOFX_RECYCLEONDELETE | FOFX_EARLYFAILURE)?;
                let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(crate::files::plain_path(path)), None)?;
                let sink: IFileOperationProgressSink = OnlyTheBin(refused.clone()).into();
                operation.DeleteItem(&item, &sink)?;
                operation.PerformOperations()?;
                Ok(())
            }
        };
        run().map_err(|_| "Windows hat sie nicht in den Papierkorb gelegt.".to_string())
    });
    if refused.load(Ordering::SeqCst) {
        return Err("Hier gibt es keinen Papierkorb, oder sie ist zu groß dafür. NOVA löscht nichts endgültig.".into());
    }
    result?;
    if std::fs::symlink_metadata(path).is_ok() {
        return Err("Sie ist gerade in Benutzung.".into());
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn recycle(_: &Path) -> Result<(), String> {
    Err("Der Papierkorb braucht Windows.".into())
}

#[cfg(test)]
mod tests {
    use super::super::walk::tests::{folder, write};

    /// Puts one tiny file into the real Recycle Bin, so it only runs when asked for:
    /// `cargo test --lib tidyup::recycle -- --ignored`
    #[test]
    #[ignore = "puts a file into the user's Recycle Bin"]
    fn a_file_goes_to_the_bin() {
        let dir = folder("recycle");
        let path = write(&dir.join("NOVA-Test fuer den Papierkorb.txt"), b"Nur ein Test, darf weg.");
        super::recycle(&path).unwrap();
        assert!(!path.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
