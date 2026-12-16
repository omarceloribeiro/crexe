# CREXE v1.0.0-preview.2

Baixe a [segunda prévia pública](https://github.com/omarceloribeiro/crexe/releases/tag/v1.0.0-preview.2) para o seu sistema. Consulte o [plano](PLANO_PROXIMO_RELEASE.md) e os [testes e pendências](validation/2026-12-16-proximo-release.md).

## Instalação e menus

Baixe o pacote do seu sistema e confira o SHA-256 com o arquivo `.sha256` correspondente. Extraia tudo antes de iniciar. A instalação é por usuário e conserva o TOML existente. Os scripts interativos executam `install`, `associate` e abrem a configuração. Sem ambiente gráfico, use apenas `./crexe install`. Registre os menus posteriormente com `./crexe associate` na sessão do usuário.

| Ambiente | Pacote e instalação | Criar uma receita |
| --- | --- | --- |
| Windows x64 | ZIP, `install.cmd` | No Explorer use **Novo → Arquivo CREXE**. Se necessário procure **Mostrar mais opções**. Com extensões ocultas, digite apenas o nome. |
| Linux x64 com GLIBC 2.35+ | Um tar.gz para a base Ubuntu 22.04 e distribuições posteriores compatíveis, `./install.sh` | No Nautilus use **Novo documento** com o modelo **Arquivo CREXE**. Ative a pasta XDG de modelos se estiver desabilitada. No Dolphin use **Criar novo**. |
| macOS 13+ | Em **Sobre Este Mac**, escolha `aarch64` para Apple Silicon ou `x86_64` para Intel. Extraia o tar.gz e abra `install.command` | Selecione uma pasta no Finder e use **Serviços → Novo arquivo CREXE**. Escolha um nome livre e salve. O serviço abre o editor. |

A base Linux se refere à engine. O sistema também precisa das bibliotecas de desktop para a interface e dos SDKs e runtimes dos programas. Use `getconf GNU_LIBC_VERSION` para conferir. No Linux, instale as ferramentas XDG, shared-mime-info e desktop-file-utils da distribuição. Para outras interfaces use o terminal. No macOS, 13 é o alvo mínimo de compilação. O auxiliar tem assinatura local ad hoc. A distribuição não tem Developer ID nem notarização. Se o Gatekeeper bloquear a abertura, verifique origem e hash antes de decidir se autoriza o item nas configurações do sistema. Mantenha as proteções globais ativas.

Os registros usam [ShellNew](https://learn.microsoft.com/en-us/windows/win32/shell/context), modelos e scripts do Nautilus, [ações do Dolphin](https://develop.kde.org/docs/apps/dolphin/service-menus/) e [Serviços do Finder](https://developer.apple.com/library/archive/documentation/Cocoa/Conceptual/SysServices/Articles/properties.html). O desktop pode exigir ativar Serviços, reabrir o gerenciador ou selecionar CREXE em **Abrir com**. A associação respeita a escolha de aplicativo do usuário.

Escreva o pedido no arquivo vazio e salve em UTF-8. Abra com dois cliques. Se estiver vazio, a abertura gráfica oferece edição antes de gerar. No menu de um `.crexe` procure as ações abaixo. No Nautilus procure **Scripts**, no Dolphin **Ações** e no Finder **Serviços**.

* **Configurar CREXE** abre as preferências. No Explorer também aparece para `.exe` e não executa o item selecionado. Equivale a `crexe configure`.
* **Abrir pasta de instalação do CREXE** abre a pasta do binário instalado (`crexe open-installation`).
* **Abrir pasta de cache do programa** abre o diretório da última compilação aprovada da receita, com fontes e saída (`crexe open-cache "Ação 42.crexe"`). A opção consulta o índice sem gerar nem executar. Uma tentativa com erro conserva o último sucesso. Se nunca houve compilação, o CREXE informa isso. Na CLI use `--cache-dir` para outra raiz.

Para remover as integrações, execute `unassociate.cmd`, `./unassociate.sh` ou `unassociate.command` antes de remover a instalação. A CLI equivalente é `crexe unassociate`. Receitas, caches e configurações são mantidos. Arquivos de integração de terceiros ou alterados localmente podem exigir revisão manual.

## Perfil e SDK

Abra **Perfis de compilação e SDKs**. Selecione **Padrão do sistema** para manter o comportamento anterior, um perfil para indicar preferência ou **Nenhum — o modelo escolhe** para deixar a escolha livre entre perfis disponíveis. Por exemplo, escreva “Faça uma calculadora em C# com WinUI 3” na receita. Uma descrição orienta o modelo. Para exigir a tecnologia, use `--profile dotnet-winui3` ou o metadado `profile` na receita Markdown. A opção explícita da CLI tem precedência na seleção de intenção. As operações explícitas dos YAML antigos permanecem sob o contrato do projeto. A preferência é independente do provedor de IA.

Clique em **Validar**. A engine verifica ferramentas e política, compila um exemplo temporário e executa um autoteste local sem IA ou janela. Esse teste não comprova o funcionamento gráfico. A restauração de bibliotecas pode usar a rede. **Instalar…** mostra a ação antes de pedir confirmação. Cancele para voltar sem iniciar o instalador. Conclua as etapas do sistema, reabra o CREXE se necessário, valide e salve a configuração. Se houver falha, confira conexão, permissão, versão do SDK, política local e a mensagem do instalador.

| Perfil | Ambiente e instalação |
| --- | --- |
| `dotnet-console` | SDK .NET 8 nos três sistemas. WinGet no Windows e instalador oficial no Linux e Mac. |
| `dotnet-winforms` e `dotnet-opengl` | Windows, SDK .NET 8. O perfil OpenGL restaura OpenTK pelo NuGet e precisa de suporte gráfico do driver. |
| `cpp-win32` | Windows, MSYS2 UCRT64 com GCC. O instalador usa WinGet e pacman na instalação padrão. |
| `dotnet-winui3` | Windows, SDK .NET 10, [WinApp CLI](https://learn.microsoft.com/en-us/windows/apps/dev-tools/winapp-cli/usage) 0.8+, modelo Microsoft.WindowsAppSDK.WinUI.CSharp.Templates e [Windows App Runtime 2](https://learn.microsoft.com/en-us/windows/apps/windows-app-sdk/downloads). Use o link do runtime e autorize o WinApp CLI na tela. |
| `c-gtk` e `c-gtk-opengl` | Linux, GCC, Make, pkg-config, GTK 3 de desenvolvimento e libepoxy para OpenGL. APT ou DNF com autorização gráfica via pkexec. Confira o gerenciador da distribuição se indisponível. |
| `objc-cocoa` e `objc-cocoa-opengl` | Mac, Command Line Tools da Apple. Conclua a instalação solicitada pelo sistema. |

O perfil WinUI 3 usa `winapp new` num diretório separado. A engine aproveita o manifesto e App.xaml e controla o projeto .NET, o ponto de entrada e o autoteste. As janelas são implementadas em C#. A execução é local, sem MSIX ou criação de certificado. O escopo de perfis aceitos pelo exportador de bundles permanece inalterado.

## Prompts editáveis

Em **Prompts de geração**, escolha o texto, altere-o e clique em **Salvar**. Use **Restaurar este prompt** ou a restauração de todos e salve novamente. Alternativamente adicione ao TOML ativo, com a preferência antes da primeira seção e as substituições em tabela própria, como em [config.example.toml](../config.example.toml).

```toml
preferred_profile = "none"

[prompts]
generate = "Implemente este pedido com uma interface em português. {{request}}"
```

Apenas as substituições são necessárias. Remova uma chave para recuperar o padrão. Mantenha uma ocorrência de cada marcador indicado. A ordem é livre. A engine valida os nomes e recusa textos vazios, controles inválidos e valores acima de 16 KiB. Não coloque segredos nos prompts. As substituições podem ser enviadas ao provedor configurado. Alterar prompts ou preferência pode provocar nova geração.

| Chave em `[prompts]` | Uso | Marcadores obrigatórios |
| --- | --- | --- |
| `generate` | Pedido inicial | `{{request}}` |
| `edit` | Evolução da revisão | `{{previous}}`, `{{sources}}`, `{{request}}` |
| `repair` | Correção de compilação ou teste | `{{previous}}`, `{{request}}`, `{{sources}}`, `{{diagnostics}}`, `{{contract}}` |
| `guidance` | Orientações comuns | `{{contract}}` |
| `selection` | Escolha automática | `{{os}}`, `{{arch}}`, `{{preference}}`, `{{contract}}`, `{{profiles}}` |
| `dotnet-winforms`, `dotnet-console` | Orientação de cada perfil | `{{profile}}`, `{{os}}`, `{{arch}}`, `{{name}}`, `{{contract}}` |
| `dotnet-opengl`, `dotnet-winui3`, `cpp-win32`, `objc-cocoa`, `objc-cocoa-opengl`, `c-gtk`, `c-gtk-opengl` | Orientação de cada perfil | `{{name}}`, `{{contract}}` |
| `reader-plan` | Planejamento de leitor | `{{contract}}` |
| `reader-dotnet`, `reader-winforms` | Instruções específicas dos leitores | Nenhum |
| `crexp` | Introdução dos documentos de especificação | Nenhum |

O [catálogo](../src/prompts.rs) contém os padrões. A engine expande os valores uma vez. O marcador `{{contract}}` insere instruções obrigatórias. Esquemas, restrições, comandos, validação dos arquivos e privacidade dos leitores continuam sob controle da engine. A importação de provedor não importa políticas, preferências ou prompts.

## Identidade e arquivos para compartilhar

O histórico de receitas textuais `.crexe` pertence à raiz de cache do usuário, ao sistema, à arquitetura e ao nome completo. No Windows a chave usa minúsculas. Nos outros sistemas usa a grafia exata. Não se igualam representações Unicode distintas. Mover ou copiar sem renomear mantém a identidade. Reaproveitar um binário também depende de conteúdo, configuração e perfil compatíveis e de integridade. Renomear começa outro histórico. Leitores internos e pacotes mantêm suas próprias regras.

Quando outra pasta contém um arquivo de mesmo nome com conteúdo diferente, a interface pede confirmação antes de compartilhar os fontes anteriores com o provedor. Cancele e renomeie para manter programas separados. Na CLI, `--rebuild` confirma a atualização com o histórico, enquanto `--fresh` recomeça sem enviar os fontes anteriores. As duas ações podem atualizar a revisão ativa do mesmo nome após sucesso.

O índice antigo por caminho é consultado na pasta original. Para texto simples movido, uma única correspondência de requisição antiga verificada pode ser adotada. Em caso de ambiguidade volte à pasta original ou recomece explicitamente. Para Markdown ou YAML antigo prefira abrir na pasta original antes da mudança. Não apague os índices ou as revisões anteriores.

Em novos builds de perfis gerenciados, `SubstManager.crexe` gera `SubstManager.exe` no Windows. O projeto interno pode continuar com o nome `CrexeApp.csproj`. Espaços, letras acentuadas, números, ponto, hífen e sublinhado são preservados quando seguros. Nomes reservados, caracteres impróprios ou nomes longos recebem um sufixo derivado do hash, respeitando 80 bytes. Comandos YAML explícitos e revisões antigas mantêm os próprios nomes.

Copie a pasta `build` completa para compartilhar um aplicativo .NET, incluindo DLLs, `.deps.json`, `.runtimeconfig.json`, recursos e subdiretórios. No destino instale o runtime compatível. Para os perfis nativos, copie o executável indicado no manifesto e recursos necessários e disponibilize as bibliotecas do sistema. Use o mesmo sistema e arquitetura. Preserve o cache aprovado. Trabalhe em uma cópia para editar os fontes.
