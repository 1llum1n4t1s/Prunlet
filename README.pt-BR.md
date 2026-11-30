[English](README.md) | [日本語](README.ja.md) | [简体中文](README.zh-CN.md) | [繁體中文](README.zh-TW.md) | [한국어](README.ko.md) | [Español](README.es.md) | [Français](README.fr.md) | [Deutsch](README.de.md) | **Português (Brasil)**

# Prunlet — Anti “blocked by policy”

O Prunlet é uma ferramenta para Windows, Macs com Apple Silicon e Linux que encaminha a exclusão de arquivos e pastas feita por agentes de IA por uma CLI e um servidor MCP dedicados, para que a limpeza pare com menos frequência por `blocked by policy`. Ele padroniza a prática de entregar ao Prunlet, desde o início, as exclusões permitidas.

Arquivos e pastas normalmente vão para a lixeira do sistema; o Prunlet não guarda registros das operações com arquivos, e a restauração fica a cargo do sistema. Ele é instalado como um aplicativo independente e, opcionalmente, você pode registrar o servidor MCP, a CLI e o hook em cada ferramenta de IA. Os destinos de links nunca são seguidos. Publicado pela Kagayoi.

## Como usá-lo contra `blocked by policy`

Entregue as exclusões permitidas à CLI desde o início, em vez de usar `Remove-Item` ou `rm`. [Detalhes](docs/readme/blocked-by-policy.md)

## Instalação e atualizações

Windows: execute o instalador com o PowerShell 7; ele verifica um manifesto assinado e se atualiza automaticamente. [Windows](docs/readme/install-windows.md) · [Mac e Linux](docs/readme/install-mac-linux.md) · [Verificação do instalador e atualização automática](docs/readme/windows-update-verification.md) · [Limpeza do instalador](docs/readme/windows-install-cleanup.md)

Registro em ferramentas de IA: [Host MCP](docs/readme/mcp-host-registration.md) · [Codex](docs/readme/codex-registration.md) · [Configuração inicial](docs/readme/initial-configuration.md)

## Uso

- [Exclusão e restauração de arquivos](docs/readme/file-deletion.md): `delete [--dry-run] [--recursive]` com `--paths-file`. [Entrada e limites](docs/readme/file-deletion-input.md) · [Resultados e restauração](docs/readme/file-deletion-results.md)
- [Espera por arquivos em uso](docs/readme/delete-queue.md): `delete-queue` e seu status.
- [Exclusão e restauração do registro](docs/readme/registry-deletion.md): somente Windows. [Restauração](docs/readme/registry-restoration.md) · [Proteção e acesso](docs/readme/registry-protection-access.md)
- [Retenção dos dados de recuperação](docs/readme/recovery-retention.md) · [Migração de dados antigos](docs/readme/legacy-migration.md)
- [Servidor MCP](docs/readme/mcp-tools.md) · [Integração com o Codex](docs/readme/codex-integration.md)
- [Solução de problemas e documentos de desenvolvimento](docs/readme/troubleshooting.md)
