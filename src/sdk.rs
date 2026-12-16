//! Local toolchain checks. The program and installer inputs come from this
//! module, never from a recipe, provider, imported TOML or generated output.
use crate::{config::Settings, executor, profiles, GeneratedFile};
use anyhow::{bail, Context, Result};
use std::{collections::BTreeMap, time::Duration};

fn example(profile: &str) -> Result<GeneratedFile> {
    let (path, content) = match profile {
        "dotnet-console" => (
            "Program.cs",
            "return args.Contains(\"--crexe-self-test\") ? 0 : 1;",
        ),
        "dotnet-winforms" => (
            "Program.cs",
            "using System.Windows.Forms; return typeof(Form).Name == \"Form\" ? 0 : 1;",
        ),
        "dotnet-opengl" => (
            "Program.cs",
            "using OpenTK.Graphics.OpenGL4; return typeof(GL).Name == \"GL\" ? 0 : 1;",
        ),
        "dotnet-winui3" => (
            "MainWindow.cs",
            r#"namespace CrexeApp;
public class MainWindow : Microsoft.UI.Xaml.Window { public MainWindow(){ Title="CREXE"; } }
public static class SelfTest { public static bool Run() => 6*7==42; }"#,
        ),
        "cpp-win32" => (
            "main.cpp",
            "#include <windows.h>\nint WINAPI wWinMain(HINSTANCE,HINSTANCE,PWSTR,int){return GetCurrentProcessId()?0:1;}\n",
        ),
        "objc-cocoa" => (
            "main.mm",
            "#import <Cocoa/Cocoa.h>\nint main(){return [NSObject class] ? 0:1;}\n",
        ),
        "objc-cocoa-opengl" => (
            "main.mm",
            "#import <Cocoa/Cocoa.h>\n#include <OpenGL/gl3.h>\nint main(){return [NSOpenGLView class] ? 0:1;}\n",
        ),
        "c-gtk" => (
            "main.c",
            "#include <gtk/gtk.h>\nint main(void){return gtk_get_major_version()!=3;}\n",
        ),
        "c-gtk-opengl" => (
            "main.c",
            "#include <gtk/gtk.h>\n#include <epoxy/gl.h>\nint main(void){return gtk_get_major_version()!=3;}\n",
        ),
        _ => bail!("Perfil sem exemplo de validação"),
    };
    Ok(GeneratedFile {
        path: path.into(),
        content: content.into(),
    })
}

pub(crate) fn validate(profile: &str, settings: &Settings) -> Result<()> {
    let mut spec = profiles::resolve("CrexeCheck", "SDK", Some(profile))?;
    let scratch = tempfile::Builder::new().prefix("crexe-sdk-").tempdir()?;
    let path = scratch.path().canonicalize()?;
    crate::paths::reject_links(&path)?;
    profiles::preflight(&spec, &path, settings)?;
    profiles::name_outputs(&mut spec, "CrexeCheck")?;
    let ctx = BTreeMap::from([("EXE_EXT".into(), std::env::consts::EXE_SUFFIX.into())]);
    let files = [example(profile)?];
    crate::apply_generated_files(&path, &files, &ctx)?;
    profiles::scaffold(&spec, &path, settings)?;
    let spec = profiles::materialize(&spec, &path, &files, &ctx)?;
    crate::orchestration::build(&spec, "host", &ctx, &path, settings, false)
}

pub(crate) fn status(result: Result<()>) -> String {
    match result {
        Ok(()) => {
            "Disponível. Compilação e autoteste concluídos. O teste não verifica o vídeo.".into()
        }
        Err(e) => {
            let message = format!("{e:#}");
            let state = if message.contains("not found")
                || message.contains("ausente")
                || message.contains("headers/libraries")
            {
                "Ausente"
            } else if message.contains("incompat")
                || message.contains("requires the .NET")
                || message.contains("requer o SDK")
            {
                "Incompatível"
            } else {
                "Erro de validação"
            };
            format!("{state} · {}. Confira a instalação, rede e permissões. Após instalar, reabra o CREXE e valide novamente.",crate::truncate(&message,650))
        }
    }
}

pub(crate) fn installation_hint(profile: &str) -> &'static str {
    match profile {
        "cpp-win32" => "WinGet instala o MSYS2. O pacman instala o compilador UCRT64 na instalação padrão.",
        "dotnet-winui3" => "WinGet instala .NET 10 e WinApp CLI. O .NET instala o modelo WinUI da Microsoft. Instale também o Windows App Runtime 2 pelo link abaixo.",
        p if p.starts_with("dotnet-") && cfg!(windows) => "Instalar o SDK .NET 8 pelo WinGet. Bibliotecas do projeto são restauradas pelo NuGet.",
        p if p.starts_with("dotnet-") => "Abrir a página oficial do SDK .NET 8. Escolha seu sistema e arquitetura e conclua o instalador.",
        p if p.starts_with("objc-") => "Solicitar a instalação das ferramentas de desenvolvimento da Apple. Conclua o diálogo do sistema.",
        _ => "No Debian/Ubuntu ou Fedora, o gerenciador do sistema instalará GCC, Make, pkg-config e GTK 3. OpenGL também requer libepoxy.",
    }
}

pub(crate) fn install(profile: &str, settings: &Settings) -> Result<String> {
    if !profiles::candidates().contains(&profile) {
        bail!("Perfil indisponível neste sistema.");
    }
    let temp = tempfile::tempdir()?;
    let run = |args: &[&str]| -> Result<()> {
        let args = args.iter().map(|a| a.to_string()).collect::<Vec<_>>();
        executor::run(
            &args,
            temp.path(),
            Some(Duration::from_secs(1200)),
            true,
            &settings.secret_names,
        )
            .context("Instalação interrompida ou recusada. Verifique a conexão, permissões e o instalador do sistema. Reabra o CREXE e valide antes de tentar novamente.")
    };
    #[cfg(windows)]
    {
        let winget = |id: &str| -> Result<()> {
            let app = std::path::PathBuf::from(
                std::env::var_os("LOCALAPPDATA").context("LOCALAPPDATA ausente")?,
            )
            .join("Microsoft/WindowsApps/winget.exe");
            if !app.is_file() {
                bail!("WinGet ausente. Atualize o Instalador de Aplicativo na Microsoft Store.");
            }
            run(&[
                app.to_str().context("Caminho do WinGet inválido")?,
                "install",
                "--id",
                id,
                "--exact",
                "--source",
                "winget",
                "--disable-interactivity",
                "--accept-source-agreements",
                "--accept-package-agreements",
            ])
        };
        let sdk = |major: &str| -> Result<()> {
            let present = executor::output(
                &["dotnet".into(), "--list-sdks".into()],
                temp.path(),
                &settings.secret_names,
            )
            .is_ok_and(|s| s.lines().any(|l| l.starts_with(&format!("{major}."))));
            if !present {
                winget(&format!("Microsoft.DotNet.SDK.{major}"))?;
            }
            Ok(())
        };
        match profile {
            "cpp-win32" => {
                let pacman = r"C:\msys64\usr\bin\pacman.exe";
                if !std::path::Path::new(pacman).is_file() {
                    winget("MSYS2.MSYS2")?;
                }
                if !std::path::Path::new(pacman).is_file() {
                    bail!(
                        "Abra o MSYS2 para concluir a instalação em C:\\msys64 e tente novamente."
                    );
                }
                run(&[
                    pacman,
                    "-S",
                    "--needed",
                    "--noconfirm",
                    "mingw-w64-ucrt-x86_64-gcc",
                ])?;
            }
            "dotnet-winui3" => {
                sdk("10")?;
                if executor::resolve_tool("winapp").is_err() {
                    winget("Microsoft.WinAppCLI")?;
                }
                let dotnet = r"C:\Program Files\dotnet\dotnet.exe";
                if !std::path::Path::new(dotnet).is_file() {
                    bail!("Reabra o CREXE após instalar o .NET 10 e confira a instalação padrão.");
                }
                run(&[
                    dotnet,
                    "new",
                    "install",
                    "Microsoft.WindowsAppSDK.WinUI.CSharp.Templates@0.0.8-alpha",
                    "--nuget-source",
                    "https://api.nuget.org/v3/index.json",
                ])?;
            }
            _ => sdk("8")?,
        }
    }
    #[cfg(target_os = "macos")]
    run(&["/usr/bin/xcode-select", "--install"])?;
    #[cfg(target_os = "linux")]
    {
        let mut args = if std::path::Path::new("/usr/bin/apt-get").is_file() {
            vec![
                "/usr/bin/pkexec",
                "/usr/bin/apt-get",
                "install",
                "-y",
                "gcc",
                "make",
                "pkg-config",
                "libgtk-3-dev",
            ]
        } else if std::path::Path::new("/usr/bin/dnf").is_file() {
            vec![
                "/usr/bin/pkexec",
                "/usr/bin/dnf",
                "install",
                "-y",
                "gcc",
                "make",
                "pkgconf-pkg-config",
                "gtk3-devel",
            ]
        } else {
            bail!("Use a central de software da sua distribuição para instalar GCC, Make, pkg-config, GTK 3 de desenvolvimento e libepoxy, depois valide.");
        };
        if !std::path::Path::new(args[0]).is_file() {
            bail!("Instale as ferramentas pela central de software do sistema. O serviço de autorização pkexec não está disponível.");
        }
        if profile == "c-gtk-opengl" {
            args.push(if args[1].ends_with("apt-get") {
                "libepoxy-dev"
            } else {
                "libepoxy-devel"
            });
        }
        run(&args)?;
    }
    Ok("Conclua as etapas do instalador. Reabra o CREXE se o PATH mudar e clique em Validar para confirmar.".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn each_host_profile_has_known_requirements_and_example() {
        for p in profiles::candidates() {
            assert!(!profiles::requirements(p).unwrap().tools.is_empty());
            assert!(example(p).is_ok());
            assert!(profiles::resolve("Test", "SDK", Some(p)).is_ok());
        }
        assert!(example("invalid").is_err());
        assert!(status(Err(anyhow::anyhow!("not found"))).starts_with("Ausente"));
        assert!(status(Err(anyhow::anyhow!("incompatible"))).starts_with("Incompatível"));
    }
    #[test]
    #[ignore = "Requires the selected SDK and any NuGet packages on the host"]
    fn sdk_minimal_build() {
        let mut settings = Settings::load(None, None, None, None).unwrap();
        let profile =
            std::env::var("CREXE_TEST_PROFILE").unwrap_or_else(|_| "dotnet-console".into());
        if profile == "dotnet-winui3" {
            settings.execution.allowed_tools.push("winapp".into());
        }
        validate(&profile, &settings).unwrap();
    }
}
