//! WinApp scaffolds the official app in a separate directory. Only the two
//! declarative resources are imported, never its packaging or launch commands.
use crate::{config::Settings, executor, paths};
use anyhow::{bail, Context, Result};
use std::{fs, path::Path};

pub(super) const PROJECT: &str = r#"<PropertyGroup>
<UseWinUI>true</UseWinUI><WinUISDKReferences>false</WinUISDKReferences>
<WindowsPackageType>None</WindowsPackageType><ApplicationManifest>app.manifest</ApplicationManifest>
<TargetPlatformMinVersion>10.0.17763.0</TargetPlatformMinVersion>
<RuntimeIdentifier>win-$([System.Runtime.InteropServices.RuntimeInformation]::ProcessArchitecture.ToString().ToLowerInvariant())</RuntimeIdentifier>
<DefineConstants>$(DefineConstants);DISABLE_XAML_GENERATED_MAIN</DefineConstants>
<RestorePackagesWithLockFile>true</RestorePackagesWithLockFile>
<RestoreLockedMode Condition="Exists('packages.lock.json')">true</RestoreLockedMode>
</PropertyGroup><ItemGroup>
<PackageReference Include="Microsoft.WindowsAppSDK" Version="[2.7.2]" />
<PackageReference Include="Microsoft.Windows.SDK.BuildTools" Version="[10.0.28000.3231]" />
</ItemGroup>"#;

pub(super) fn preflight(workspace: &Path, settings: &Settings) -> Result<()> {
    settings
        .execution
        .authorize("winapp")
        .context("Para usar WinUI, autorize o WinApp CLI nas Configurações e salve.")?;
    let version = executor::output(
        &["winapp".into(), "--version".into()],
        workspace,
        &settings.secret_names,
    )?;
    let mut parts = version
        .trim()
        .split('.')
        .take(2)
        .map(|s| s.parse::<u32>().ok());
    if !matches!(
        (parts.next(), parts.next()),
        (Some(Some(1..)), _) | (Some(Some(0)), Some(Some(8..)))
    ) {
        bail!("WinApp CLI incompatível. Instale a versão 0.8 ou superior.");
    }
    let templates = executor::output(
        &["dotnet".into(), "new".into(), "uninstall".into()],
        workspace,
        &settings.secret_names,
    )?;
    if !templates
        .lines()
        .any(|s| s.trim() == "Microsoft.WindowsAppSDK.WinUI.CSharp.Templates")
    {
        bail!("Modelo WinUI ausente. Use Instalar no perfil dotnet-winui3.");
    }
    Ok(())
}

pub(super) fn scaffold(workspace: &Path, settings: &Settings) -> Result<()> {
    let temp = tempfile::Builder::new().prefix("crexe-winui-").tempdir()?;
    let args = [
        "winapp",
        "new",
        "--template",
        "winui",
        "--name",
        "CrexeApp",
        "--output",
        "app",
        "--template-version",
        "installed",
        "--use-defaults",
        "--json",
    ]
    .map(String::from);
    executor::run(&args,temp.path(),settings.execution.timeout("build",None),true,&settings.secret_names).context("O WinApp CLI não conseguiu criar o template WinUI. Verifique o SDK, o modelo e a conexão com o NuGet.")?;
    for name in ["app.manifest", "App.xaml"] {
        let source = temp.path().join("app").join(name);
        paths::reject_links(&source)?;
        if !source.is_file() || source.metadata()?.len() > 65536 {
            bail!("Recurso inválido do modelo WinUI");
        }
        fs::copy(source, workspace.join(name))?;
    }
    fs::write(
        workspace.join("CrexeStartup.cs"),
        include_str!("winui_startup.cs"),
    )?;
    Ok(())
}
