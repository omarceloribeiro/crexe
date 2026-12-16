//! Engine-owned project conventions; no model-supplied build command is executed.
use anyhow::{bail, Result};
use serde_json::json;
use serde_yaml::Value;

mod native;
mod winui;

pub(crate) fn default_profile() -> &'static str {
    if cfg!(windows) {
        // Finding a command does not prove SDK compatibility; preflight verifies it.
        if super::executor::resolve_tool("dotnet").is_err()
            && super::executor::resolve_tool("g++").is_ok()
        {
            "cpp-win32"
        } else {
            "dotnet-winforms"
        }
    } else if cfg!(target_os = "macos") {
        "objc-cocoa"
    } else if cfg!(target_os = "linux") {
        "c-gtk"
    } else {
        "dotnet-console"
    }
}

#[derive(serde::Serialize)]
pub(crate) struct Requirements {
    pub language: &'static str,
    pub tools: &'static [&'static str],
    pub sdk: &'static str,
}

pub(crate) fn requirements(profile: &str) -> Result<Requirements> {
    let (language, tools, sdk): (_, &[_], _) = match profile {
        "dotnet-winforms" => ("C#", &["dotnet"], ".NET 8 SDK / Windows Forms"),
        "dotnet-console" => ("C#", &["dotnet"], ".NET 8 SDK"),
        "dotnet-winui3" => (
            "C# / WinUI 3",
            &["dotnet", "winapp"],
            ".NET 10 SDK, WinApp CLI 0.8+, modelo WinUI da Microsoft e Windows App Runtime 2",
        ),
        "dotnet-opengl" => (
            "C# / OpenGL",
            &["dotnet"],
            ".NET 8 SDK / OpenTK 4.9.4 / Windows OpenGL 3.3 driver",
        ),
        "cpp-win32" => (
            "C++17",
            &["g++"],
            "MinGW-w64 / Win32, matching the engine architecture",
        ),
        "objc-cocoa-opengl" => (
            "Objective-C++17 / OpenGL",
            &["clang++"],
            "Apple Clang / Cocoa / deprecated OpenGL framework / OpenGL 3.2 core driver",
        ),
        "objc-cocoa" => (
            "Objective-C++17",
            &["clang++"],
            "Apple Clang / Cocoa SDK, matching the engine architecture",
        ),
        "c-gtk-opengl" => (
            "C17 / OpenGL",
            &["gcc", "make", "pkg-config"],
            "GTK3 and libepoxy development headers / GtkGLArea / OpenGL 3.3 driver",
        ),
        "c-gtk" => (
            "C17",
            &["gcc", "make", "pkg-config"],
            "GTK3 development headers and libraries, matching the engine architecture",
        ),
        _ => bail!("Unknown intent profile '{profile}'"),
    };
    Ok(Requirements {
        language,
        tools,
        sdk,
    })
}

pub(crate) fn resolve(name: &str, prompt: &str, requested: Option<&str>) -> Result<Value> {
    let profile = requested.unwrap_or_else(|| default_profile());
    if matches!(
        profile,
        "cpp-win32" | "objc-cocoa" | "c-gtk" | "objc-cocoa-opengl" | "c-gtk-opengl"
    ) {
        return native::resolve(name, prompt, profile);
    }
    if !matches!(
        profile,
        "dotnet-winforms" | "dotnet-console" | "dotnet-opengl" | "dotnet-winui3"
    ) {
        bail!("Unknown intent profile '{profile}'; available: dotnet-winforms, dotnet-console, dotnet-opengl, dotnet-winui3, cpp-win32, objc-cocoa, objc-cocoa-opengl, c-gtk, c-gtk-opengl");
    }
    if matches!(
        profile,
        "dotnet-winforms" | "dotnet-opengl" | "dotnet-winui3"
    ) && !cfg!(windows)
    {
        bail!("{profile} requires a Windows host");
    }
    let winui = profile == "dotnet-winui3";
    let opengl = profile == "dotnet-opengl";
    let gui = profile != "dotnet-console";
    let output = if gui { "WinExe" } else { "Exe" };
    let framework = if winui {
        "net10.0-windows10.0.26100.0"
    } else if gui {
        "net8.0-windows"
    } else {
        "net8.0"
    };
    let forms = if profile == "dotnet-winforms" {
        "<UseWindowsForms>true</UseWindowsForms>"
    } else {
        ""
    };
    let packages = if winui {
        winui::PROJECT
    } else if opengl {
        "<ItemGroup><PackageReference Include=\"OpenTK\" Version=\"[4.9.4]\" /></ItemGroup><PropertyGroup><RestorePackagesWithLockFile>true</RestorePackagesWithLockFile><RestoreLockedMode Condition=\"Exists('packages.lock.json')\">true</RestoreLockedMode></PropertyGroup>"
    } else {
        ""
    };
    let project = format!("<Project Sdk=\"Microsoft.NET.Sdk\"><PropertyGroup><OutputType>{output}</OutputType><TargetFramework>{framework}</TargetFramework>{forms}<ImplicitUsings>enable</ImplicitUsings><Nullable>enable</Nullable><AssemblyName>CrexeApp</AssemblyName></PropertyGroup>{packages}</Project>\n");
    let system = crate::prompts::profile(&Default::default(), profile, name)?;
    // Commands own their process groups and terminate descendants at completion.
    // Do not share a persistent compiler/server with another concurrent build.
    let mut spec = serde_yaml::to_value(json!({
        "version": "1.0", "meta": {"name": name},
        "engine_profile": profile, "engine_project": project,
        "selectors": {"target": {"fallback": "host"}},
        "prompt": {"system": system, "user_by_target": {"host": prompt}},
        "policies": {"timeoutSeconds": {"build": 180, "test": 30}, "commandAllowlist": { std::env::consts::OS: ["dotnet"] }},
        "targets": {"host": {
            "build": {"steps": [{"cmd": ["dotnet", "build", "CrexeApp.csproj", "--disable-build-servers", "--configuration", "Release", "--output", "build", "--nologo"]}]},
            "test": {"steps": [{"cmd": ["dotnet", "build/CrexeApp.dll", "--crexe-self-test"]}]},
            "run": {"cmd": ["build/CrexeApp{{EXE_EXT}}"]}
        }}
    }))?;
    if opengl || winui {
        spec["targets"]["host"]["build"]["steps"] = serde_yaml::to_value(json!([
            {"cmd": ["dotnet", "restore", "CrexeApp.csproj", "--disable-build-servers", "--use-lock-file", "--nologo"]},
            {"cmd": ["dotnet", "build", "CrexeApp.csproj", "--disable-build-servers", "--no-restore", "--configuration", "Release", "--output", "build", "--nologo"]}
        ]))?;
    }
    if winui {
        spec["targets"]["host"]["test"]["steps"][0]["cmd"] =
            serde_yaml::to_value(json!(["build/CrexeApp{{EXE_EXT}}", "--crexe-self-test"]))?;
    }
    Ok(spec)
}

// Use the filename, never display metadata or model text, for build outputs.
// A suffix keeps different unsafe names distinct after sanitizing/truncating.
pub(crate) fn artifact_name(stem: &str) -> String {
    use sha2::{Digest, Sha256};
    let mut safe = String::new();
    for ch in stem.chars() {
        if safe.len() + ch.len_utf8() > 80 {
            break;
        }
        safe.push(if ch.is_alphanumeric() || " ._-".contains(ch) {
            ch
        } else {
            '_'
        });
    }
    let safe = safe.trim_matches([' ', '.', '-']);
    let reserved = crate::paths::relative_file(safe).is_err()
        || crate::project::reserved(safe)
        || matches!(
            safe.to_ascii_lowercase().as_str(),
            "build"
                | "bin"
                | "obj"
                | "publish"
                | "target"
                | "sh"
                | "cmd"
                | "bash"
                | "powershell"
                | "crexebuild.mk"
                | "crexeapp.csproj"
        )
        || safe.rsplit_once('.').is_some_and(|(_, ext)| {
            ["bat", "cmd", "ps1", "sh"]
                .iter()
                .any(|s| ext.eq_ignore_ascii_case(s))
        });
    if !reserved && safe == stem {
        return safe.to_owned();
    }
    let suffix = format!("{:x}", Sha256::digest(stem.as_bytes()));
    // Leave room for the separator and digest, including after UTF-8 truncation.
    // The name must also pass the bundle validator when read back unchanged.
    let prefix = if reserved {
        "App"
    } else {
        &safe[..safe.floor_char_boundary(69)]
    };
    format!("{prefix}-{}", &suffix[..10])
}

// Called after resolving the final profile and before writing any project file.
// Legacy project filenames, namespaces and explicit YAML commands stay intact.
pub(crate) fn name_outputs(spec: &mut Value, stem: &str) -> Result<()> {
    let name = artifact_name(stem);
    if let Some(project) = spec["engine_project"].as_str() {
        spec["engine_project"] = Value::String(project.replace(
            "<AssemblyName>CrexeApp</AssemblyName>",
            &format!("<RootNamespace>CrexeApp</RootNamespace><AssemblyName>{name}</AssemblyName>"),
        ));
    }
    let host = &mut spec["targets"]["host"];
    let rename = |args: &mut Value| -> Result<()> {
        for arg in args
            .as_sequence_mut()
            .ok_or_else(|| anyhow::anyhow!("Invalid profile commands"))?
        {
            if let Some(raw) = arg.as_str() {
                if matches!(
                    raw,
                    "CrexeApp"
                        | "CrexeApp.exe"
                        | "CrexeApp-publish"
                        | "CrexeApp-publish.exe"
                        | "CrexeApp{{EXE_EXT}}"
                        | "build/CrexeApp.dll"
                        | "build/CrexeApp{{EXE_EXT}}"
                ) {
                    *arg = Value::String(raw.replace("CrexeApp", &name));
                }
            }
        }
        Ok(())
    };
    rename(&mut host["run"]["cmd"])?;
    for operation in ["build", "publish", "test"] {
        if let Some(steps) = host
            .get_mut(operation)
            .and_then(|op| op.get_mut("steps"))
            .and_then(Value::as_sequence_mut)
        {
            for step in steps {
                rename(&mut step["cmd"])?;
            }
        }
    }
    Ok(())
}

pub(crate) fn validate_files(spec: &Value, files: &[super::GeneratedFile]) -> Result<()> {
    if super::get_path(spec, &["engine_profile"]).is_none() {
        return Ok(());
    }
    let run = crate::get_cmd(spec, &["targets", "host", "run", "cmd"])?[0]
        .replace("{{EXE_EXT}}", std::env::consts::EXE_SUFFIX);
    for file in files {
        let path = file.path.replace('\\', "/").to_lowercase();
        if spec["engine_profile"].as_str() == Some("dotnet-winui3")
            && (!path.ends_with(".cs") || path == "crexestartup.cs")
        {
            bail!(
                "WinUI aceita somente fontes .cs. O projeto e a inicialização pertencem à engine."
            );
        }
        if path == run.to_lowercase()
            || path.starts_with("build/")
            || path.starts_with("obj/")
            || path.ends_with(".csproj")
            || path.ends_with(".props")
            || path.ends_with(".targets")
            || path.ends_with("nuget.config")
            || path.ends_with("packages.lock.json")
            || path.ends_with("crexebuild.mk")
        {
            bail!(
                "Project and dependency files are owned by the engine: {}",
                file.path
            );
        }
    }
    Ok(())
}

pub(crate) fn available(
    name: &str,
    prompt: &str,
    workspace: &std::path::Path,
    settings: &super::config::Settings,
) -> Result<Vec<String>> {
    let candidates = candidates();
    let mut profiles = Vec::new();
    let mut failures = Vec::new();
    for candidate in candidates {
        match resolve(name, prompt, Some(candidate))
            .and_then(|spec| preflight(&spec, workspace, settings))
        {
            Ok(()) => profiles.push((*candidate).into()),
            Err(error) => failures.push(format!("{candidate}: {error}")),
        }
    }
    if profiles.is_empty() {
        bail!(
            "Nenhum perfil disponível; verifique os SDKs e ferramentas locais. {}",
            failures.join("; ")
        );
    }
    Ok(profiles)
}

pub(crate) fn candidates() -> &'static [&'static str] {
    if cfg!(windows) {
        &[
            "dotnet-winforms",
            "dotnet-console",
            "cpp-win32",
            "dotnet-opengl",
            "dotnet-winui3",
        ]
    } else if cfg!(target_os = "macos") {
        &["objc-cocoa", "objc-cocoa-opengl", "dotnet-console"]
    } else {
        &["c-gtk", "c-gtk-opengl", "dotnet-console"]
    }
}

pub(crate) fn selection_prompt(
    name: &str,
    allowed: &[String],
    preferred: &str,
    settings: &super::config::Settings,
) -> Result<String> {
    let mut contracts = Vec::new();
    for profile in allowed {
        contracts.push(json!({"profile":profile,"contract":crate::prompts::profile(&settings.prompts,profile,name)?}));
    }
    let preference = match settings.preferred_profile.as_deref() {
        Some("none") => {
            "Choose freely. Honor the technology requested in the current recipe when available. "
                .into()
        }
        Some(p) if allowed.iter().any(|a| a == p) => format!(
            "Prefer profile {p} unless the current recipe requests another supported technology. "
        ),
        _ => format!("Prefer profile {preferred}, especially for small changes to the baseline. "),
    };
    crate::prompts::render(
        &settings.prompts,
        "selection",
        &[
            ("os", std::env::consts::OS),
            ("arch", std::env::consts::ARCH),
            ("preference", &preference),
            ("profiles", &serde_json::to_string(&contracts)?),
        ],
    )
}

pub(crate) fn scaffold(
    spec: &Value,
    workspace: &std::path::Path,
    settings: &super::config::Settings,
) -> Result<()> {
    if spec.get("engine_profile").and_then(Value::as_str) == Some("dotnet-winui3") {
        winui::scaffold(workspace, settings)?;
    }
    if let Some(project) = super::get_path(spec, &["engine_project"]).and_then(Value::as_str) {
        let path = workspace.join("CrexeApp.csproj");
        std::fs::write(&path, project).map_err(|e| anyhow::anyhow!("Não foi possível gravar o projeto temporário {}. Verifique permissões e arquivos em uso. {e}", path.display()))?;
    }
    Ok(())
}

pub(crate) fn preflight(
    spec: &Value,
    workspace: &std::path::Path,
    settings: &super::config::Settings,
) -> Result<()> {
    let Some(profile) = super::get_path(spec, &["engine_profile"]).and_then(Value::as_str) else {
        return Ok(());
    };
    if profile.starts_with("dotnet-") {
        settings.execution.authorize("dotnet")?;
        let sdks = super::executor::output(
            &["dotnet".into(), "--list-sdks".into()],
            workspace,
            &settings.secret_names,
        )?;
        if profile == "dotnet-winui3" {
            if !sdks.lines().any(|line| line.starts_with("10.")) {
                bail!("WinUI 3 requer o SDK .NET 10.");
            }
            return winui::preflight(workspace, settings);
        }
        if !sdks.lines().any(|line| line.starts_with("8.")) {
            bail!("This profile requires the .NET 8 SDK; install it before generating. A runtime alone is insufficient.");
        }
    } else {
        native::preflight(profile, workspace, settings)?;
    }
    Ok(())
}

pub(crate) fn materialize(
    spec: &Value,
    workspace: &std::path::Path,
    files: &[super::GeneratedFile],
    ctx: &std::collections::BTreeMap<String, String>,
) -> Result<Value> {
    native::materialize(spec, workspace, files, ctx)
}

#[cfg(test)]
mod output_tests {
    use super::*;
    #[test]
    fn filenames_are_safe_stable_and_distinct() {
        for n in [
            "SubstManager",
            "DiskScope",
            "Ação 52",
            "ObjBinCleaner",
            "IsoCreator",
            "café.v2",
        ] {
            assert_eq!(artifact_name(n), n);
        }
        for n in [
            "CON",
            "Lpt1.txt",
            "../x",
            "a%PATH%",
            "x & y",
            ";echo $HOME",
            "-file",
            "build",
            "NUL",
            "",
            ".",
            "cmd",
        ] {
            let clean = artifact_name(n);
            assert_ne!(clean, n);
            assert!(crate::paths::relative_file(&clean).is_ok());
            assert_eq!(artifact_name(&clean), clean);
        }
        for stem in ["é".repeat(100), format!("{}?", "字".repeat(26))] {
            let clean = artifact_name(&stem);
            assert!(clean.len() <= 80);
            assert_eq!(artifact_name(&clean), clean);
        }
        assert_ne!(artifact_name("abc?"), artifact_name("abc*"));
        assert_ne!(
            artifact_name(&"é".repeat(100)),
            artifact_name(&"é".repeat(101))
        );
    }
}
