[English](README.md) | [日本語](README.ja.md) | [简体中文](README.zh-CN.md) | [繁體中文](README.zh-TW.md) | [한국어](README.ko.md) | **Español** | [Français](README.fr.md) | [Deutsch](README.de.md) | [Português (Brasil)](README.pt-BR.md)

# Prunlet — Anti “blocked by policy”

Prunlet es una herramienta para Windows, Mac con Apple Silicon y Linux que canaliza el borrado de archivos y carpetas por parte de agentes de IA a través de una CLI y un servidor MCP dedicados, para que la limpieza se detenga con menos frecuencia por `blocked by policy`. Establece como norma entregar a Prunlet, desde el principio, los borrados permitidos.

Los archivos y las carpetas van normalmente a la papelera del sistema; Prunlet no guarda registros de las operaciones con archivos y la restauración queda en manos del sistema. Se instala como una aplicación independiente y, opcionalmente, puedes registrar su servidor MCP, su CLI y su hook en cada herramienta de IA. Nunca se siguen los destinos de los enlaces. Publicado por Kagayoi.

## Cómo usarlo contra `blocked by policy`

Entrega los borrados permitidos a la CLI desde el principio, en lugar de usar `Remove-Item` o `rm`. [Detalles](docs/readme/blocked-by-policy.md)

## Instalación y actualizaciones

Windows: ejecuta el instalador con PowerShell 7; verifica un manifiesto firmado y se actualiza automáticamente. [Windows](docs/readme/install-windows.md) · [Mac y Linux](docs/readme/install-mac-linux.md) · [Verificación del instalador y actualización automática](docs/readme/windows-update-verification.md) · [Limpieza del instalador](docs/readme/windows-install-cleanup.md)

Registro en herramientas de IA: [Host MCP](docs/readme/mcp-host-registration.md) · [Codex](docs/readme/codex-registration.md) · [Configuración inicial](docs/readme/initial-configuration.md)

## Uso

- [Borrado y restauración de archivos](docs/readme/file-deletion.md): `delete [--dry-run] [--recursive]` con `--paths-file`. [Entrada y límites](docs/readme/file-deletion-input.md) · [Resultados y restauración](docs/readme/file-deletion-results.md)
- [Espera de archivos en uso](docs/readme/delete-queue.md): `delete-queue` y su estado.
- [Borrado y restauración del registro](docs/readme/registry-deletion.md): solo Windows. [Restauración](docs/readme/registry-restoration.md) · [Protección y acceso](docs/readme/registry-protection-access.md)
- [Retención de los datos de recuperación](docs/readme/recovery-retention.md) · [Migración de datos antiguos](docs/readme/legacy-migration.md)
- [Servidor MCP](docs/readme/mcp-tools.md) · [Integración con Codex](docs/readme/codex-integration.md)
- [Solución de problemas y documentos de desarrollo](docs/readme/troubleshooting.md)
