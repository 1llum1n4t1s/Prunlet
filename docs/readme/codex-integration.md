# Integration with Codex

See the [integration guide](../integration.md) for shared MCP registration on Windows, inspection of deletion input and how to unregister. See each installation procedure for the MCP registration examples and hook startup arguments on macOS and Linux. [macOS installation](../macos.md) · [Linux installation](../linux.md)

The hook denies direct deletions it recognizes and returns the detected command and the shell interpretation as the reason. When the shell is unknown, the judgement is a candidate and not a confirmed local deletion. If search strings or remote scripts are denied, check the [hook inspection scope](../integration.md#hookの検査範囲). The CLI the hook points to deletes targets on the permitted host OS. It does not replace deletions or input automatically. Codex's approvals and management policies stay in effect.
