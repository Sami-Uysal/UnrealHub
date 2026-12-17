use crate::{Code, Error, jobs::Control};
use std::path::Path;

pub(crate) fn recycle(path: &Path, control: &Control) -> Result<(), Error> {
    control.check()?;
    let failed = |detail: String| Error::new(Code::RecycleFailed, path, detail);
    system::recycle(path, control).map_err(&failed)?;
    if path.symlink_metadata().is_ok() {
        return Err(failed("folder was not moved".into()));
    }
    Ok(())
}

#[cfg(windows)]
mod system {
    use crate::jobs::Control;
    use std::{
        path::Path,
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        },
        thread,
    };
    use windows::{
        Win32::{
            Foundation::E_ABORT,
            System::Com::{
                CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
                CoUninitialize,
            },
            UI::Shell::{
                FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FOF_WANTNUKEWARNING,
                FOFX_EARLYFAILURE, FOFX_RECYCLEONDELETE, FileOperation, IFileOperation,
                IFileOperationProgressSink, IFileOperationProgressSink_Impl, IShellItem,
                SHCreateItemFromParsingName, TSF_DELETE_RECYCLE_IF_POSSIBLE,
            },
        },
        core::{HRESULT, HSTRING, PCWSTR, Ref, Result, implement},
    };

    pub fn recycle(path: &Path, control: &Control) -> std::result::Result<(), String> {
        let work = || unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
            let result = delete(path, control);
            CoUninitialize();
            result
        };
        thread::scope(|scope| scope.spawn(work).join())
            .map_err(|_| "recycle thread stopped".to_string())?
            .map_err(|error| error.to_string())
    }

    unsafe fn delete(path: &Path, control: &Control) -> Result<()> {
        unsafe {
            let operation: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
            operation.SetOperationFlags(
                FOF_ALLOWUNDO
                    | FOF_NOCONFIRMATION
                    | FOF_NOERRORUI
                    | FOF_SILENT
                    | FOF_WANTNUKEWARNING
                    | FOFX_EARLYFAILURE
                    | FOFX_RECYCLEONDELETE,
            )?;
            let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(path), None)?;
            let recycled = Arc::new(AtomicBool::new(false));
            let guard: IFileOperationProgressSink = Guard {
                control: control.clone(),
                recycled: recycled.clone(),
            }
            .into();
            operation.DeleteItem(&item, &guard)?;
            operation.PerformOperations()?;
            let aborted = operation.GetAnyOperationsAborted()?.as_bool();
            if aborted || !recycled.load(Ordering::Relaxed) {
                return Err(E_ABORT.into());
            }
            Ok(())
        }
    }

    #[implement(IFileOperationProgressSink)]
    struct Guard {
        control: Control,
        recycled: Arc<AtomicBool>,
    }

    impl IFileOperationProgressSink_Impl for Guard_Impl {
        fn PreDeleteItem(&self, flags: u32, _: Ref<IShellItem>) -> Result<()> {
            let recyclable = flags & TSF_DELETE_RECYCLE_IF_POSSIBLE.0 as u32 != 0;
            if recyclable && !self.control.cancel.is_cancelled() {
                Ok(())
            } else {
                Err(E_ABORT.into())
            }
        }

        fn StartOperations(&self) -> Result<()> {
            Ok(())
        }
        fn FinishOperations(&self, _: HRESULT) -> Result<()> {
            Ok(())
        }
        fn PreRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> {
            Ok(())
        }
        fn PostRenameItem(
            &self,
            _: u32,
            _: Ref<IShellItem>,
            _: &PCWSTR,
            _: HRESULT,
            _: Ref<IShellItem>,
        ) -> Result<()> {
            Ok(())
        }
        fn PreMoveItem(
            &self,
            _: u32,
            _: Ref<IShellItem>,
            _: Ref<IShellItem>,
            _: &PCWSTR,
        ) -> Result<()> {
            Ok(())
        }
        fn PostMoveItem(
            &self,
            _: u32,
            _: Ref<IShellItem>,
            _: Ref<IShellItem>,
            _: &PCWSTR,
            _: HRESULT,
            _: Ref<IShellItem>,
        ) -> Result<()> {
            Ok(())
        }
        fn PreCopyItem(
            &self,
            _: u32,
            _: Ref<IShellItem>,
            _: Ref<IShellItem>,
            _: &PCWSTR,
        ) -> Result<()> {
            Ok(())
        }
        fn PostCopyItem(
            &self,
            _: u32,
            _: Ref<IShellItem>,
            _: Ref<IShellItem>,
            _: &PCWSTR,
            _: HRESULT,
            _: Ref<IShellItem>,
        ) -> Result<()> {
            Ok(())
        }
        fn PostDeleteItem(
            &self,
            _: u32,
            _: Ref<IShellItem>,
            result: HRESULT,
            item: Ref<IShellItem>,
        ) -> Result<()> {
            let recycled = result.is_ok() && item.is_some();
            self.recycled.store(recycled, Ordering::Relaxed);
            Ok(())
        }
        fn PreNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> {
            Ok(())
        }
        fn PostNewItem(
            &self,
            _: u32,
            _: Ref<IShellItem>,
            _: &PCWSTR,
            _: &PCWSTR,
            _: u32,
            _: HRESULT,
            _: Ref<IShellItem>,
        ) -> Result<()> {
            Ok(())
        }
        fn UpdateProgress(&self, _: u32, _: u32) -> Result<()> {
            Ok(())
        }
        fn ResetTimer(&self) -> Result<()> {
            Ok(())
        }
        fn PauseTimer(&self) -> Result<()> {
            Ok(())
        }
        fn ResumeTimer(&self) -> Result<()> {
            Ok(())
        }
    }
}

#[cfg(not(windows))]
mod system {
    use crate::jobs::Control;
    use std::{path::Path, process::Command};

    pub fn recycle(path: &Path, _: &Control) -> Result<(), String> {
        let mut command = if cfg!(target_os = "macos") {
            let script = "on run argv\ntell application \"Finder\" to delete POSIX file (item 1 of argv)\nend run";
            let mut command = Command::new("osascript");
            command.args(["-e", script]);
            command
        } else {
            let mut command = Command::new("gio");
            command.args(["trash", "--"]);
            command
        };
        let output = command
            .arg(path)
            .output()
            .map_err(|error| error.to_string())?;
        if output.status.success() {
            Ok(())
        } else {
            Err(String::from_utf8_lossy(&output.stderr).trim().to_string())
        }
    }
}
