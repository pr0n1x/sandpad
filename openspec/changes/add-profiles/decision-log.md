# Decision log

## D1 (2026-12-23) — Reserve -p for profiles

- **Status:** accepted
- **Decided by:** user
- **Question:** Which options should select grants and profiles?
- **Decision:** "I want to rename argument -p to -a like --access or --allow and use -p for --profile."
- **Alternatives:** Keeping -p for grants would make a name like root ambiguous.
- **Consequences:** Update the launcher, editor, helpers, diagnostics and examples together.

## D2 (2026-12-23) — Share one profile file

- **Status:** accepted
- **Decided by:** user
- **Question:** Where should profiles live and how should they be updated?
- **Decision:** "~/sandpad/profile.toml." "parameters of the profile are overriden by cli arguments" "--save-profile <profile-name> writes arguments after user confirmation warning"
- **Alternatives:** One file per profile would change the requested path.
- **Consequences:** Preserve unrelated profiles and require consent before writing.

## D3 (2026-12-23) — Store reusable options as argument arrays

- **Status:** accepted
- **Decided by:** agent (assumption; confirm at review)
- **Question:** How should grants and reusable options be represented?
- **Decision:** Use --allow and store each named entry as an array of strings in [profiles]. Save the effective options and exit. Exclude commands, profile selectors, saving and resets.
- **Alternatives:** --access is less explicit as a verb. A command string needs shell quoting. Saving app arguments can persist secrets.
- **Consequences:** Profiles can be copied with overrides. Prompt on creation and replacement and show the actual options.

## D4 (2026-12-23) — Replace lists on explicit overrides

- **Status:** accepted
- **Decided by:** agent (assumption; confirm at review)
- **Question:** Which profile values survive CLI overrides?
- **Decision:** Replace each supplied list, treating the ordered bind options as one list and access grants including X11 as one list. CLI session mode takes precedence. Positive flags otherwise enable features.
- **Alternatives:** Appending could leave an unintended grant or keep a different primary interface.
- **Consequences:** Check combined options after merging. Compare sandboxes by their effective options. Keep references and overrides separate in the editor.

## D5 (2026-12-23) — Accept equals syntax and comma-separated grants

- **Status:** accepted
- **Decided by:** user
- **Question:** How should several grants be supplied?
- **Decision:** "you can keep -a=usb. having a comma separated list in that param would be nice"
- **Alternatives:** Requiring repetition would make common combinations verbose.
- **Consequences:** Test -a=usb,camera and preserve a single grant list on save.

## D6 (2026-12-23) — Use one named table per profile

- **Status:** accepted
- **Decided by:** user
- **Question:** How should the file present a profile's options?
- **Decision:** "We don't need a profiles section." "params should be named and simple for human." Use a top-level table such as [vpnina101] with network, ip-route and dns fields. This supersedes the representation in D3.
- **Alternatives:** The argument array under a profiles table hides the settings among CLI tokens and adds a redundant level.
- **Consequences:** Show the table in the save prompt. The CLI overrides, confirmation and scope of saved settings still apply.

## D7 (2026-12-23) — Keep profile fields scalar

- **Status:** accepted
- **Decided by:** agent (assumption; confirm at review)
- **Question:** How can the named form preserve switches and ordered repeated settings?
- **Decision:** Use TOML booleans for switches, strings for values, and comma-separated grants and DNS addresses. Use network = true for plain -n. Add numeric suffixes starting at -2 for repeated network, listen, bind, workdir, ro-bind or own settings, keeping file order.
- **Alternatives:** Splitting paths at commas would corrupt valid paths. Grouping by bind type would lose interleaved mount order.
- **Consequences:** Tests must round-trip repeated options and literal names, and reject unknown keys and incorrect types.

## D8 (2026-12-23) — Read either permission format and write arrays

- **Status:** accepted
- **Decided by:** user
- **Question:** How should a profile express permission grants?
- **Decision:** For allow, accept a string with one or more comma-separated permissions or an array of individual permission names. Always write an array when saving allow. This supersedes D7 for allow only.
- **Alternatives:** Requiring arrays on input would prevent loading existing string grants.
- **Consequences:** Handwritten strings continue to work. A confirmed save normalizes just the selected entry. CLI syntax stays the same.
