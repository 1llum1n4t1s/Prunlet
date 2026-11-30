[English](README.md) | [日本語](README.ja.md) | [简体中文](README.zh-CN.md) | [繁體中文](README.zh-TW.md) | [한국어](README.ko.md) | [Español](README.es.md) | **Français** | [Deutsch](README.de.md) | [Português (Brasil)](README.pt-BR.md)

# Prunlet — Anti “blocked by policy”

Prunlet est un outil pour Windows, les Mac Apple Silicon et Linux qui fait passer la suppression de fichiers et de dossiers par les agents d'IA par une CLI et un serveur MCP dédiés, afin que le nettoyage s'arrête moins souvent sur `blocked by policy`. Il fixe comme règle de confier à Prunlet, dès le départ, les suppressions autorisées.

Les fichiers et dossiers vont normalement dans la corbeille du système ; Prunlet ne conserve aucun journal des opérations sur les fichiers et la restauration est laissée au système. Il s'installe comme une application autonome, et vous pouvez, en option, enregistrer son serveur MCP, sa CLI et son hook dans chaque outil d'IA. Les cibles des liens ne sont jamais suivies. Publié par Kagayoi.

## L'utiliser contre `blocked by policy`

Confiez les suppressions autorisées à la CLI dès le départ, au lieu de `Remove-Item` ou `rm`. [Détails](docs/readme/blocked-by-policy.md)

## Installation et mises à jour

Windows : lancez l'installateur avec PowerShell 7 ; il vérifie un manifeste signé et se met à jour automatiquement. [Windows](docs/readme/install-windows.md) · [Mac et Linux](docs/readme/install-mac-linux.md) · [Vérification de l'installateur et mise à jour automatique](docs/readme/windows-update-verification.md) · [Nettoyage de l'installateur](docs/readme/windows-install-cleanup.md)

Enregistrement dans les outils d'IA : [Hôte MCP](docs/readme/mcp-host-registration.md) · [Codex](docs/readme/codex-registration.md) · [Configuration initiale](docs/readme/initial-configuration.md)

## Utilisation

- [Suppression et restauration de fichiers](docs/readme/file-deletion.md) : `delete [--dry-run] [--recursive]` avec `--paths-file`. [Entrée et limites](docs/readme/file-deletion-input.md) · [Résultats et restauration](docs/readme/file-deletion-results.md)
- [Attente des fichiers en cours d'utilisation](docs/readme/delete-queue.md) : `delete-queue` et son état.
- [Suppression et restauration du registre](docs/readme/registry-deletion.md) : Windows uniquement. [Restauration](docs/readme/registry-restoration.md) · [Protection et accès](docs/readme/registry-protection-access.md)
- [Conservation des données de récupération](docs/readme/recovery-retention.md) · [Migration des anciennes données](docs/readme/legacy-migration.md)
- [Serveur MCP](docs/readme/mcp-tools.md) · [Intégration de Codex](docs/readme/codex-integration.md)
- [Dépannage et documents de développement](docs/readme/troubleshooting.md)
