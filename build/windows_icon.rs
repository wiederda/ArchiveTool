use std::{env, fs, path::PathBuf, process::Command};

fn sdk_resource_compiler() -> Option<PathBuf> {
    let root = PathBuf::from(env::var_os("ProgramFiles(x86)")?).join("Windows Kits/10/bin");
    let host = env::var("HOST").ok()?;
    let architecture = if host.starts_with("aarch64") {
        "arm64"
    } else if host.starts_with("x86_64") {
        "x64"
    } else {
        "x86"
    };
    let mut versions: Vec<_> = fs::read_dir(root)
        .ok()?
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .collect();
    versions.sort();
    versions
        .into_iter()
        .rev()
        .map(|version| version.join(architecture).join("rc.exe"))
        .find(|path| path.is_file())
}

fn main() {
    let package = env::var("CARGO_PKG_NAME").unwrap();
    let icon_name = match package.as_str() {
        "archive" => "archivetool.ico",
        "archive-cli" => "archivetool-cli.ico",
        _ => return,
    };
    let icon = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap())
        .join("../../assets/icons")
        .join(icon_name);
    println!("cargo:rerun-if-changed={}", icon.display());
    println!("cargo:rerun-if-env-changed=RC");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    fs::copy(&icon, out.join("app.ico")).expect("Windows-Icon konnte nicht kopiert werden");
    fs::write(out.join("app.rc"), "1 ICON \"app.ico\"\n").unwrap();
    let msvc = env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc");
    let compiler = env::var_os("RC").unwrap_or_else(|| {
        if msvc {
            sdk_resource_compiler()
                .unwrap_or_else(|| PathBuf::from("rc.exe"))
                .into_os_string()
        } else {
            "windres".into()
        }
    });
    let resource = if msvc { "app.res" } else { "app.o" };
    let mut command = Command::new(compiler);
    command.current_dir(&out);
    if msvc {
        command.args(["/nologo", "/fo", resource, "app.rc"]);
    } else {
        command.args([
            "--input",
            "app.rc",
            "--output",
            resource,
            "--output-format=coff",
        ]);
    }
    let status = command
        .status()
        .expect("Windows-Ressourcencompiler fehlt (RC kann gesetzt werden)");
    assert!(
        status.success(),
        "Windows-Icon konnte nicht kompiliert werden"
    );
    println!(
        "cargo:rustc-link-arg-bin={package}={}",
        out.join(resource).display()
    );
}
