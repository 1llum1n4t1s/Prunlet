[English](README.md) | [日本語](README.ja.md) | [简体中文](README.zh-CN.md) | [繁體中文](README.zh-TW.md) | [한국어](README.ko.md) | [Español](README.es.md) | [Français](README.fr.md) | **Deutsch** | [Português (Brasil)](README.pt-BR.md)

# Prunlet — Anti “blocked by policy”

Prunlet ist ein Werkzeug für Windows, Apple-Silicon-Macs und Linux, das das Löschen von Dateien und Ordnern durch KI-Agenten über eine eigene CLI und einen eigenen MCP-Server leitet, damit Aufräumarbeiten seltener an `blocked by policy` scheitern. Es legt als Standard fest, erlaubte Löschungen von Anfang an an Prunlet zu übergeben.

Dateien und Ordner landen normalerweise im Papierkorb des Betriebssystems; Prunlet führt keine Protokolle über Dateioperationen, und die Wiederherstellung bleibt dem Betriebssystem überlassen. Es wird als eigenständige App installiert, und optional können Sie den MCP-Server, die CLI und den Hook in jedem KI-Tool registrieren. Linkziele werden nie verfolgt. Herausgegeben von Kagayoi.

## Einsatz gegen `blocked by policy`

Übergeben Sie erlaubte Löschungen von Anfang an der CLI, statt `Remove-Item` oder `rm` zu verwenden. [Details](docs/readme/blocked-by-policy.md)

## Installation und Updates

Windows: Führen Sie das Installationsprogramm mit PowerShell 7 aus; es prüft ein signiertes Manifest und aktualisiert sich automatisch. [Windows](docs/readme/install-windows.md) · [Mac und Linux](docs/readme/install-mac-linux.md) · [Prüfung des Installationsprogramms und automatische Updates](docs/readme/windows-update-verification.md) · [Aufräumen nach der Installation](docs/readme/windows-install-cleanup.md)

Registrierung in KI-Tools: [MCP-Host](docs/readme/mcp-host-registration.md) · [Codex](docs/readme/codex-registration.md) · [Ersteinrichtung](docs/readme/initial-configuration.md)

## Verwendung

- [Dateien löschen und wiederherstellen](docs/readme/file-deletion.md): `delete [--dry-run] [--recursive]` mit `--paths-file`. [Eingabe und Grenzen](docs/readme/file-deletion-input.md) · [Ergebnisse und Wiederherstellung](docs/readme/file-deletion-results.md)
- [Warten auf Dateien in Benutzung](docs/readme/delete-queue.md): `delete-queue` und dessen Status.
- [Registry löschen und wiederherstellen](docs/readme/registry-deletion.md): nur Windows. [Wiederherstellung](docs/readme/registry-restoration.md) · [Schutz und Zugriff](docs/readme/registry-protection-access.md)
- [Aufbewahrung der Wiederherstellungsdaten](docs/readme/recovery-retention.md) · [Migration alter Daten](docs/readme/legacy-migration.md)
- [MCP-Server](docs/readme/mcp-tools.md) · [Codex-Integration](docs/readme/codex-integration.md)
- [Fehlerbehebung und Entwicklungsdokumente](docs/readme/troubleshooting.md)
