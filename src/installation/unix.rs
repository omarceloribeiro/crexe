//! Per-user desktop files. A receipt only authorizes replacing the exact
//! bytes we installed at an expected path. Never follow links or remove trees.
use anyhow::{bail, Context, Result};
use fs2::FileExt;
use std::{
    collections::BTreeMap,
    fs,
    io::Write,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::Command,
};

struct Asset {
    path: PathBuf,
    bytes: Vec<u8>,
    executable: bool,
}
type Receipt = BTreeMap<PathBuf, String>;

fn update(root: &Path, assets: Vec<Asset>, install: bool) -> Result<()> {
    let receipt = root.join("desktop-files.json");
    let lock = root.join(".desktop.lock");
    for path in [&receipt, &lock] {
        crate::paths::reject_links(path)?;
    }
    fs::create_dir_all(root)?;
    let guard = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(lock)?;
    guard
        .try_lock_exclusive()
        .context("Outra operação de integração está em andamento")?;
    let mut owned: Receipt = if receipt.try_exists()? {
        serde_json::from_slice(&fs::read(&receipt)?)?
    } else {
        Receipt::new()
    };
    for asset in &assets {
        crate::paths::reject_links(&asset.path)?;
        if !asset.path.is_absolute() {
            bail!("Use pastas absolutas para a integração");
        }
        if install
            && asset.path.try_exists()?
            && (!asset.path.is_file()
                || owned.get(&asset.path) != Some(&crate::cache::hash(&asset.path)?))
        {
            bail!("Arquivo existente preservado. Escolha outro nome para ele antes de instalar a integração do CREXE. {}",asset.path.display());
        }
    }
    for asset in assets {
        let path = &asset.path;
        if install {
            let parent = path.parent().unwrap();
            fs::create_dir_all(parent)?;
            let mut stage = tempfile::NamedTempFile::new_in(parent)?;
            stage.write_all(&asset.bytes)?;
            stage
                .as_file()
                .set_permissions(fs::Permissions::from_mode(if asset.executable {
                    0o755
                } else {
                    0o644
                }))?;
            if owned.contains_key(path) {
                stage.persist(path)?;
            } else {
                stage.persist_noclobber(path)?;
            }
            owned.insert(path.to_owned(), crate::cache::hash(path)?);
        } else if let Some(hash) = owned.remove(path) {
            if path.is_file() && crate::cache::hash(path)? == hash {
                fs::remove_file(path)?;
            }
        }
        let mut staged = tempfile::NamedTempFile::new_in(root)?;
        staged.write_all(&serde_json::to_vec(&owned)?)?;
        staged.persist(&receipt)?;
    }
    if owned.is_empty() && receipt.try_exists()? {
        fs::remove_file(receipt)?;
    }
    Ok(())
}

pub(super) fn associate(exe: &Path) -> Result<()> {
    change(exe, true)
}
pub(super) fn unassociate(exe: &Path) -> Result<()> {
    change(exe, false)
}

#[cfg(target_os = "linux")]
fn change(exe: &Path, install: bool) -> Result<()> {
    let home = PathBuf::from(std::env::var_os("HOME").context("HOME ausente")?);
    let data = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".local/share"));
    let templates = Command::new("xdg-user-dir")
        .arg("TEMPLATES")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| PathBuf::from(s.trim_end_matches('\n')))
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| home.join("Templates"));
    let mut assets = linux_assets(exe, &data, &templates)?;
    if templates == home {
        // XDG folders mapped to HOME are disabled. Do not create files in HOME.
        assets.retain(|a| a.path.parent() != Some(&home));
        println!("Modelos XDG desabilitados. Ative uma pasta de modelos para o Nautilus ou use Criar Novo no Dolphin.");
    }
    update(&super::root()?, assets, install)?;
    for (tool, dir) in [
        ("update-mime-database", "mime"),
        ("update-desktop-database", "applications"),
    ] {
        if !Command::new(tool)
            .arg(data.join(dir))
            .status()
            .is_ok_and(|s| s.success())
        {
            eprintln!("Não foi possível atualizar {dir}. Instale {tool} e repita a associação.");
        }
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn linux_assets(exe: &Path, data: &Path, templates: &Path) -> Result<Vec<Asset>> {
    let text = exe.to_str().context("Caminho UTF-8 necessário")?;
    if text.chars().any(char::is_control) {
        bail!("Caminho inválido");
    }
    let desktop = text
        .replace('\\', r"\\\\")
        .replace('"', r#"\\""#)
        .replace('$', r"\\$")
        .replace('`', r"\\`")
        .replace('%', "%%");
    let shell = format!("'{}'", text.replace('\'', "'\\''"));
    let mut files = vec![];
    let mut add = |path: PathBuf, body: String, executable: bool| {
        files.push(Asset {
            path,
            bytes: body.into_bytes(),
            executable,
        })
    };
    add(templates.join("Arquivo CREXE.crexe"), String::new(), false);
    add(data.join("mime/packages/org.crexe.xml"),r#"<?xml version="1.0" encoding="UTF-8"?>
<mime-info xmlns="http://www.freedesktop.org/standards/shared-mime-info">
<mime-type type="application/x-crexe"><comment>Arquivo CREXE</comment><glob pattern="*.crexe"/></mime-type>
</mime-info>
"#.into(),false);
    add(data.join("applications/org.crexe.desktop"),format!("[Desktop Entry]\nType=Application\nName=CREXE\nExec=\"{desktop}\" exec --ui -- %f\nMimeType=application/x-crexe;\nTerminal=false\nNoDisplay=true\n"),false);
    add(data.join("applications/org.crexe.configure.desktop"),format!("[Desktop Entry]\nType=Application\nName=Configurar CREXE\nExec=\"{desktop}\" configure\nTerminal=false\nCategories=Utility;\n"),false);
    let mut kde=String::from("[Desktop Entry]\nType=Service\nMimeType=application/x-crexe;\nActions=edit;configure;install;cache;\nX-KDE-RequiredNumberOfUrls=1\n");
    for (id, label, args, file) in [
        ("edit", "Editar receita CREXE", "edit --", true),
        ("configure", "Configurar CREXE", "configure", false),
        (
            "install",
            "Abrir pasta de instalação do CREXE",
            "open-installation --ui",
            false,
        ),
        (
            "cache",
            "Abrir pasta de cache do programa",
            "open-cache --ui --",
            true,
        ),
    ] {
        kde.push_str(&format!(
            "\n[Desktop Action {id}]\nName={label}\nExec=\"{desktop}\" {args} {}\n",
            if file { "%f" } else { "" }
        ));
        let argument = if file { "\"$1\"" } else { "" };
        add(data.join("nautilus/scripts").join(label),format!("#!/bin/sh\n[ \"$#\" = 1 ] || exit 0\ncase \"$1\" in *.[cC][rR][eE][xX][eE]) exec {shell} {args} {argument} ;; esac\n"),true);
    }
    add(data.join("kio/servicemenus/crexe.desktop"), kde, true);
    // Dolphin also reads XDG templates on recent versions.
    if templates != data.join("templates") {
        add(
            data.join("templates/.source/crexe.crexe"),
            String::new(),
            false,
        );
        add(data.join("templates/crexe.desktop"),"[Desktop Entry]\nType=Link\nName=Arquivo CREXE\nIcon=text-x-generic\nURL=.source/crexe.crexe\n".into(),false);
    }
    Ok(files)
}

#[cfg(target_os = "macos")]
fn change(exe: &Path, install: bool) -> Result<()> {
    let app = exe
        .parent()
        .context("Instalação inválida")?
        .join("CREXE.app");
    let assets = vec![
        Asset {
            path: app.join("Contents/Info.plist"),
            bytes: include_bytes!("mac/Info.plist").to_vec(),
            executable: false,
        },
        Asset {
            path: app.join("Contents/MacOS/CREXE"),
            bytes: include_bytes!(concat!(env!("OUT_DIR"), "/CREXE.app/Contents/MacOS/CREXE"))
                .to_vec(),
            executable: true,
        },
        Asset {
            path: app.join("Contents/_CodeSignature/CodeResources"),
            bytes: include_bytes!(concat!(
                env!("OUT_DIR"),
                "/CREXE.app/Contents/_CodeSignature/CodeResources"
            ))
            .to_vec(),
            executable: false,
        },
    ];
    let register = |flag: &str| -> Result<()> {
        let status=Command::new("/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister").arg(flag).arg(&app).status()?;
        if !status.success() {
            bail!(
                "O Finder não registrou a integração do CREXE. Verifique os Serviços e Abrir com."
            );
        }
        Ok(())
    };
    if !install
        && app.join("Contents/MacOS/CREXE").is_file()
        && super::root()?.join("desktop-files.json").is_file()
    {
        register("-u")?;
    }
    update(&super::root()?, assets, install)?;
    if install {
        register("-f")?;
    } else {
        for sub in ["Contents/_CodeSignature", "Contents/MacOS", "Contents", ""] {
            let _ = fs::remove_dir(app.join(sub));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn repeated_install_and_removal_preserve_foreign_and_modified_files() {
        let t = tempfile::tempdir().unwrap();
        let path = t.path().join("Modelo.crexe");
        let assets = || {
            vec![Asset {
                path: path.clone(),
                bytes: vec![],
                executable: false,
            }]
        };
        fs::write(&path, "personal").unwrap();
        assert!(update(t.path(), assets(), true).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"personal");
        fs::remove_file(&path).unwrap();
        for _ in 0..2 {
            update(t.path(), assets(), true).unwrap();
        }
        fs::write(&path, "edited").unwrap();
        for _ in 0..2 {
            update(t.path(), assets(), false).unwrap();
        }
        assert_eq!(fs::read(&path).unwrap(), b"edited");
    }
    #[cfg(target_os = "linux")]
    #[test]
    fn localized_templates_and_quoted_paths() {
        let t = tempfile::tempdir().unwrap();
        let templates = t.path().join("Modelos");
        let assets = linux_assets(
            &t.path().join("Usuário d'água $ 50%/crexe"),
            &t.path().join("data"),
            &templates,
        )
        .unwrap();
        update(t.path(), assets, true).unwrap();
        assert!(templates.join("Arquivo CREXE.crexe").is_file());
        let desktop =
            fs::read_to_string(t.path().join("data/applications/org.crexe.desktop")).unwrap();
        assert!(desktop.contains("50%%/crexe") && desktop.contains("-- %f"));
    }
}
