use std::path::Path;

// Browser smoke tests create live profiles below web/. Embed only application
// assets so their locked databases and screenshots never enter the desktop app.
fn copy_web_assets(source: &Path, target: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(target)?;
    for entry in std::fs::read_dir(source)? {
        let entry = entry?;
        let name = entry.file_name();
        let name_text = name.to_string_lossy();
        if name_text.starts_with('.') || name_text == "artifacts" || name_text == "boot-smoke.mjs" {
            continue;
        }
        let path = entry.path();
        let destination = target.join(&name);
        if entry.file_type()?.is_dir() {
            copy_web_assets(&path, &destination)?;
        } else if entry.file_type()?.is_file() {
            println!("cargo:rerun-if-changed={}", path.display());
            let data = std::fs::read(&path)?;
            if std::fs::read(&destination).ok().as_deref() != Some(data.as_slice()) {
                std::fs::write(destination, data)?;
            }
        }
    }
    Ok(())
}

fn main() {
    copy_web_assets(Path::new("../web"), Path::new(".frontend-assets"))
        .expect("copying desktop web assets");
    tauri_build::build()
}
