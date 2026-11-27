# Registering with Codex (optional, Windows)

Only to register everything with Codex at once, add `-RegisterCodex -RegisterAgentInstructions` to the installer. This registers Codex's MCP server, the hook for the native executable, and shared instructions that use the Prunlet CLI from the start, into CodexHome (`CODEX_HOME`, or `%USERPROFILE%\.codex` if unset).

After installing or updating with `-RegisterCodex`, open `/hooks` in Codex, review the Prunlet hook definition and trust it. The installer does not change trust settings; `requiresHookTrust` in its result tells you this step is needed. Restart Codex and confirm that the MCP server, shared instructions and hook are loaded. See the [integration guide](../integration.md#登録) for registering and unregistering.

`-RegisterAgentInstructions` registers `PRUNLET.md` in the Codex home, with a dedicated reference and the absolute paths of the installed executable and configuration in the shared `AGENTS.md`. Without adding anything to each repository, it instructs Codex to delete with the Prunlet CLI on CMD from the start. If the executable or configuration path cannot be expressed safely in CMD, choose the MCP server, which uses the same core. Leave this option out if you do not want the shared instructions changed.

The auto-update switches only to candidates whose registrations, including the shared instructions, need no change. If the registered `PRUNLET.md` differs only in CRLF versus LF, the existing file is kept. If a registration would need to be overwritten, or a user change to a registration is detected, the update is held. When updating manually, specify the same `-RegisterAgentInstructions` if the shared instructions are registered. See [shared agent instructions](../integration.md#エージェント共通指示).

For hook behavior and the integration guide, see [Codex integration](codex-integration.md).
