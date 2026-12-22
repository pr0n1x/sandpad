# Decision log

## D1 (2026-12-23) — Preserve the shared link at execution

- **Status:** accepted
- **Decided by:** agent (assumption for review)
- **Question:** Why do direct and Bash invocations of the same script select different project roots?
- **Decision:** Preserve the invocation path for relative executables when the link and its target are shared. Keep the resolved target as fallback for hidden paths.
- **Alternatives:** Calling Bash explicitly only covers Bash scripts. Always using the link would break commands whose link is hidden by the private home.
- **Consequences:** Fresh and joined commands can locate their project by the link and their own helpers by the target without exposing more files.
