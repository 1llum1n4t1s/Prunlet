[English](README.md) | [日本語](README.ja.md) | [简体中文](README.zh-CN.md) | [繁體中文](README.zh-TW.md) | **한국어** | [Español](README.es.md) | [Français](README.fr.md) | [Deutsch](README.de.md) | [Português (Brasil)](README.pt-BR.md)

# Prunlet — Anti “blocked by policy”

Prunlet은 Windows, Apple Silicon Mac, Linux용 도구로, AI 에이전트의 파일·폴더 삭제를 전용 CLI와 MCP 서버로 모아 정리 작업이 `blocked by policy`로 멈추는 일을 줄입니다. 허용된 삭제는 처음부터 Prunlet에 맡기는 방식으로 통일합니다.

파일과 폴더는 보통 OS 휴지통으로 이동합니다. Prunlet은 파일 작업 기록을 저장하지 않으며, 복원은 OS에 맡깁니다. 독립 실행형 앱으로 설치하고, MCP 서버·CLI·훅은 각 AI 도구에 선택적으로 등록할 수 있습니다. 링크 대상은 따라가지 않습니다. 배포자는 Kagayoi입니다.

## `blocked by policy`에 대처하기

`Remove-Item`이나 `rm` 대신, 허용된 삭제를 처음부터 CLI에 맡깁니다. [자세히 보기](docs/readme/blocked-by-policy.md)

## 설치 및 업데이트

Windows: PowerShell 7로 설치 프로그램을 실행합니다. 서명된 매니페스트를 검증하고 자동으로 업데이트합니다. [Windows](docs/readme/install-windows.md) · [Mac 및 Linux](docs/readme/install-mac-linux.md) · [설치 프로그램 검증과 자동 업데이트](docs/readme/windows-update-verification.md) · [설치 프로그램 정리](docs/readme/windows-install-cleanup.md)

AI 도구에 등록: [MCP 호스트](docs/readme/mcp-host-registration.md) · [Codex](docs/readme/codex-registration.md) · [초기 설정](docs/readme/initial-configuration.md)

## 사용법

- [파일 삭제와 복원](docs/readme/file-deletion.md): `--paths-file`과 함께 쓰는 `delete [--dry-run] [--recursive]`. [입력과 제한](docs/readme/file-deletion-input.md) · [결과와 복원](docs/readme/file-deletion-results.md)
- [사용 중인 파일 대기](docs/readme/delete-queue.md): `delete-queue`와 상태 확인.
- [레지스트리 삭제와 복원](docs/readme/registry-deletion.md): Windows 전용. [복원](docs/readme/registry-restoration.md) · [보호와 접근](docs/readme/registry-protection-access.md)
- [복구 데이터 보존](docs/readme/recovery-retention.md) · [이전 데이터 마이그레이션](docs/readme/legacy-migration.md)
- [MCP 서버](docs/readme/mcp-tools.md) · [Codex 연동](docs/readme/codex-integration.md)
- [문제 해결 및 개발 문서](docs/readme/troubleshooting.md)
