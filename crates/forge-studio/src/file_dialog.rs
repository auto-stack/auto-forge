//! Native OS file/folder picker abstraction (`FileDialogPort`) with Windows
//! STA WinForms dialog support and deterministic test injection.

use std::path::PathBuf;
use std::sync::Arc;

pub trait FileDialogPort: Send + Sync {
    fn pick_open_file(&self, title: &str, filters: &[(&str, &str)]) -> Option<PathBuf>;
    fn pick_folder(&self, title: &str) -> Option<PathBuf>;
}

#[derive(Debug, Default, Clone, Copy)]
pub struct NativeFileDialog;

pub fn default_file_dialog() -> Arc<dyn FileDialogPort> {
    Arc::new(NativeFileDialog)
}

#[cfg(target_os = "windows")]
fn escape_ps_single_quoted(raw: &str) -> String {
    raw.replace('\'', "''")
}

#[cfg(target_os = "windows")]
fn run_powershell_dialog(script: &str) -> Option<PathBuf> {
    let out = std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-STA", "-Command", script])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if text.is_empty() {
        None
    } else {
        Some(PathBuf::from(text))
    }
}

impl FileDialogPort for NativeFileDialog {
    fn pick_open_file(&self, title: &str, filters: &[(&str, &str)]) -> Option<PathBuf> {
        #[cfg(target_os = "windows")]
        {
            let filter_str = if filters.is_empty() {
                "All Files (*.*)|*.*".to_string()
            } else {
                filters
                    .iter()
                    .map(|(label, pat)| format!("{label} ({pat})|{pat}"))
                    .collect::<Vec<_>>()
                    .join("|")
            };
            let title_ps = escape_ps_single_quoted(title);
            let filter_ps = escape_ps_single_quoted(&filter_str);
            let script = format!(
                "Add-Type -AssemblyName System.Windows.Forms; \
                 $dlg = New-Object System.Windows.Forms.OpenFileDialog; \
                 $dlg.Title = '{title_ps}'; \
                 $dlg.Filter = '{filter_ps}'; \
                 if ($dlg.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) {{ \
                   [Console]::Out.Write($dlg.FileName) \
                 }}"
            );
            run_powershell_dialog(&script)
        }
        #[cfg(not(target_os = "windows"))]
        {
            let _ = (title, filters);
            None
        }
    }

    fn pick_folder(&self, title: &str) -> Option<PathBuf> {
        #[cfg(target_os = "windows")]
        {
            let title_ps = escape_ps_single_quoted(title);
            let script = format!(
                "Add-Type -AssemblyName System.Windows.Forms; \
                 $dlg = New-Object System.Windows.Forms.FolderBrowserDialog; \
                 $dlg.Description = '{title_ps}'; \
                 $dlg.UseDescriptionForTitle = $true; \
                 if ($dlg.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) {{ \
                   [Console]::Out.Write($dlg.SelectedPath) \
                 }}"
            );
            run_powershell_dialog(&script)
        }
        #[cfg(not(target_os = "windows"))]
        {
            let _ = title;
            None
        }
    }
}
